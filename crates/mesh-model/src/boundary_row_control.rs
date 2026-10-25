//! Explicit first-interior joining rows. These are finite cage constraints, not G1 guarantees.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Row<S = f64> {
    pub start_station: usize,
    pub directions: Vec<[S; 3]>,
    /// Physical boundary-to-control distances, one per contiguous boundary station.
    pub spacing: Vec<S>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params<S = f64> {
    pub boundary_anchor: [S; 3],
    pub anchor_tolerance: S,
    pub rows: Vec<Row<S>>,
    pub max_displacement: S,
    pub max_distance: S,
    pub max_boundary_angle_radians: S,
    #[serde(default)]
    pub allow_sheet_boundary: bool,
}
fn floor(x: f64) -> f32 {
    let y = x as f32;
    if f64::from(y) > x { y.next_down() } else { y }
}
/// Direct authored placement; compose subsequent constrained fairing with `controls` as pins.
pub fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    pins: &[VertexId],
    p: &Params,
) -> Result<OperationPlan, ModelError> {
    // Bound the compatibility copy before allocating depth metadata.
    if p.rows.is_empty() || p.rows.len() > 16 {
        return Err(invalid(
            "boundary row requires 1..64 distinct quads, 1..16 rows, finite anchor and positive bounded distances/angle",
        ));
    }
    if p.rows.iter().any(|row| {
        !(2..=32).contains(&row.directions.len()) || row.spacing.len() != row.directions.len()
    }) {
        return Err(invalid(
            "boundary rows require 2..32 contiguous station directions with matching spacing",
        ));
    }
    let mut plan = build_depths(
        source,
        faces,
        pins,
        p,
        &p.rows
            .iter()
            .map(|r| (vec![r.spacing.clone()], 1.))
            .collect::<Vec<_>>(),
    )?;
    plan.vertex_roles
        .retain(|name, _| !name.contains("_depth_"));
    Ok(plan)
}

pub(crate) fn build_depths(
    source: &PolyMesh,
    faces: &[FaceId],
    pins: &[VertexId],
    p: &Params,
    depths: &[(Vec<Vec<f64>>, f64)],
) -> Result<OperationPlan, ModelError> {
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
    boundary_extrude::source_budget(source)?;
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
            quad_edit::eligible_quad(source, f, true)?;
            Ok(f.vertices.clone())
        })
        .collect::<Result<Vec<_>, ModelError>>()?;
    let (mut boundary, _) = quad_junction::disk(&polygons, None)?;
    let candidates = boundary
        .iter()
        .enumerate()
        .filter(|(_, v)| {
            let d =
                std::array::from_fn(|k| f64::from(source.vertices[v][k]) - p.boundary_anchor[k]);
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
            let target = std::array::from_fn(|k| {
                f64::from(source.vertices[&v][k]) + spacing * direction[k] / length
            });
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
    let mut mesh = source.clone();
    let scale = quad_support_rows::feature_scale(source, faces)?;
    for (&v, &target) in &targets {
        let delta = std::array::from_fn(|k| target[k] - f64::from(source.vertices[&v][k]));
        if dot(delta, delta).sqrt() > p.max_displacement {
            return Err(unsupported("boundary row target exceeds max_displacement"));
        }
        mesh.vertices
            .insert(v, boundary_extrude::represented(target, scale)?);
        if dot(
            sub(mesh.vertices[&v], source.vertices[&v]),
            sub(mesh.vertices[&v], source.vertices[&v]),
        )
        .sqrt()
            > p.max_displacement
        {
            return Err(unsupported(
                "boundary row represented movement exceeds max_displacement",
            ));
        }
    }
    boundary_resample::audit(&mesh, &targets, faces)?;
    for id in faces {
        quad_edit::eligible_quad(&mesh, &mesh.faces[id], true)?;
        for triangle in face_triangles(source, &source.faces[id])? {
            let a = triangle.map(|i| source.vertices[&source.faces[id].vertices[i]]);
            let ideal = triangle.map(|i| {
                let v = source.faces[id].vertices[i];
                targets
                    .get(&v)
                    .copied()
                    .unwrap_or(source.vertices[&v].map(f64::from))
            });
            let difference = |a: [f64; 3], b: [f64; 3]| std::array::from_fn(|k| a[k] - b[k]);
            if dot(
                cross(sub(a[1], a[0]), sub(a[2], a[0])),
                cross(
                    difference(ideal[1], ideal[0]),
                    difference(ideal[2], ideal[0]),
                ),
            ) <= 0.
            {
                return Err(unsupported("boundary row would invert an ideal triangle"));
            }
            let b = triangle.map(|i| mesh.vertices[&mesh.faces[id].vertices[i]]);
            if dot(
                cross(sub(a[1], a[0]), sub(a[2], a[0])),
                cross(sub(b[1], b[0]), sub(b[2], b[0])),
            ) <= 0.
            {
                return Err(unsupported(
                    "boundary row would invert a represented triangle",
                ));
            }
        }
    }
    quad_patch_replace::audit_distance(source, faces, &mesh, faces, floor(p.max_distance))?;
    surface_matched_bridge::audit_boundary(
        source,
        &mesh,
        faces,
        &owners,
        floor(p.max_boundary_angle_radians),
    )?;
    let mut plan = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([
            ("patch".into(), faces.to_vec()),
            ("faces".into(), faces.to_vec()),
        ]),
        faces.iter().map(|id| (*id, vec![*id])).collect(),
    )?;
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
    boundary_extrude::install_edge_role(&mut plan, "matched_boundary", &matched);
    boundary_extrude::install_edge_role(&mut plan, "sheet_boundary", &sheet);
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (PolyMesh, Vec<FaceId>, Params) {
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
        let p = Params {
            boundary_anchor: source.vertices[&boundary[0]].map(f64::from),
            anchor_tolerance: 1e-5,
            rows: vec![Row {
                start_station: start,
                directions,
                spacing,
            }],
            max_displacement: 0.2,
            max_distance: 0.3,
            max_boundary_angle_radians: 0.3,
            allow_sheet_boundary: true,
        };
        (source, faces, p)
    }
    #[test]
    fn curved_whole_row_preserves_topology_fields_boundary_and_pins() {
        let (source, faces, p) = fixture();
        let trial = build(&source, &faces, &[], &p).unwrap();
        let pin = *source
            .vertices
            .keys()
            .find(|v| {
                !trial.vertex_roles["boundary"].contains(v)
                    && !trial.vertex_roles["controls"].contains(v)
            })
            .unwrap();
        let plan = build(&source, &faces, &[pin], &p).unwrap();
        assert_eq!(plan.topology.vertices[&pin], source.vertices[&pin]);
        assert_eq!(plan.vertex_roles["controls"].len(), 2);
        assert_eq!(plan.topology.faces, source.faces);
        assert_eq!(plan.topology.edges, source.edges);
        assert_eq!(plan.topology.game_attributes, source.game_attributes);
        for v in &plan.vertex_roles["boundary"] {
            assert_eq!(plan.topology.vertices[v], source.vertices[v]);
        }
        for (&v, point) in &source.vertices {
            if !plan.vertex_roles["controls"].contains(&v) {
                assert_eq!(plan.topology.vertices[&v], *point);
            }
        }
        for (i, &v) in plan.vertex_roles["row_0"].iter().enumerate() {
            let b = plan.vertex_roles["boundary"]
                [(p.rows[0].start_station + i) % plan.vertex_roles["boundary"].len()];
            let delta = sub(plan.topology.vertices[&v], source.vertices[&b]);
            assert!((dot(delta, delta).sqrt() - p.rows[0].spacing[i]).abs() < 1e-6);
        }
        assert!(build(&source, &faces, &[plan.vertex_roles["controls"][0]], &p).is_err());
    }
    #[test]
    fn rejects_duplicate_partial_invalid_and_unbounded_controls() {
        let (source, faces, p) = fixture();
        let mut bad = p.clone();
        bad.rows.push(bad.rows[0].clone());
        assert!(build(&source, &faces, &[], &bad).is_err());
        let mut bad = p.clone();
        bad.rows[0].spacing.pop();
        assert!(build(&source, &faces, &[], &bad).is_err());
        let mut bad = p.clone();
        bad.max_displacement = 1e-8;
        assert!(build(&source, &faces, &[], &bad).is_err());
        let mut bad = p.clone();
        bad.rows[0].directions[0] = [f64::NAN, 0., 0.];
        assert!(build(&source, &faces, &[], &bad).is_err());
        let mut bad = p.clone();
        bad.rows[0].directions[0] = bad.rows[0].directions[0].map(|x| -x);
        assert!(build(&source, &faces, &[], &bad).is_err());
        let mut bad = p;
        bad.allow_sheet_boundary = false;
        assert!(build(&source, &faces, &[], &bad).is_err());
    }
    #[test]
    fn multiple_rows_and_exterior_neighbor_angles_are_audited() {
        let (source, faces, mut p) = fixture();
        let polygons = faces
            .iter()
            .map(|id| source.faces[id].vertices.clone())
            .collect::<Vec<_>>();
        let (boundary, _) = quad_junction::disk(&polygons, None).unwrap();
        let start = p.rows[0].start_station;
        let second = (start + boundary.len() / 2) % boundary.len();
        let mut directions = vec![];
        let mut spacing = vec![];
        for i in 0..2 {
            let v = boundary[(second + i) % boundary.len()];
            let w = source
                .edges
                .values()
                .filter(|e| e.vertices.contains(&v))
                .flat_map(|e| e.vertices)
                .find(|v| !boundary.contains(v))
                .unwrap();
            let d = sub(source.vertices[&w], source.vertices[&v]);
            directions.push(d);
            spacing.push(dot(d, d).sqrt() * 0.95);
        }
        p.rows.push(Row {
            start_station: second,
            directions,
            spacing,
        });
        assert_eq!(
            build(&source, &faces, &[], &p).unwrap().vertex_roles["controls"].len(),
            4
        );
        // Extend the actual curved sheet with an unselected exterior ring.
        let mut text = String::new();
        for y in -1..=5 {
            for x in -1..=5 {
                text.push_str(&format!("v {x} {y} {}\n", 0.01 * (y * y) as f64));
            }
        }
        for y in 0..6 {
            for x in 0..6 {
                let a = y * 7 + x + 1;
                text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 8, a + 7));
            }
        }
        let mut exterior = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
            .unwrap()
            .mesh;
        for f in exterior.faces.values_mut() {
            f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        }
        let selected = exterior
            .faces
            .iter()
            .filter(|(_, f)| {
                f.vertices.iter().all(|v| {
                    let q = exterior.vertices[v];
                    q[0] >= 0. && q[0] <= 4. && q[1] >= 0. && q[1] <= 4.
                })
            })
            .map(|(&id, _)| id)
            .collect::<Vec<_>>();
        p.allow_sheet_boundary = false;
        let plan = build(&exterior, &selected, &[], &p).unwrap();
        assert_eq!(plan.edge_roles["matched_boundary"].len(), 16);
        for (&id, f) in &exterior.faces {
            if !selected.contains(&id) {
                assert_eq!(plan.topology.faces[&id], *f);
            }
        }
        p.max_boundary_angle_radians = 1e-7;
        assert!(
            build(&exterior, &selected, &[], &p)
                .unwrap_err()
                .to_string()
                .contains("sampled boundary angle")
        );
    }
    #[test]
    fn multi_depth_strips_preserve_fields_and_reject_overlap_and_pins() {
        let (source, faces, p) = fixture();
        let mut params = boundary_blending_rows::Params {
            boundary_anchor: p.boundary_anchor,
            anchor_tolerance: p.anchor_tolerance,
            rows: vec![boundary_blending_rows::Row {
                start_station: p.rows[0].start_station,
                directions: p.rows[0].directions.clone(),
                spacing: vec![p.rows[0].spacing.clone(), p.rows[0].spacing.clone()],
                slope_falloff: 0.5,
            }],
            max_displacement: 0.4,
            max_distance: 0.5,
            max_boundary_angle_radians: 0.5,
            allow_sheet_boundary: true,
        };
        for spacing in [
            vec![],
            vec![vec![1.]],
            vec![vec![f64::NAN; 2]],
            vec![vec![0.; 2]],
        ] {
            let mut invalid = params.clone();
            invalid.rows[0].spacing = spacing;
            assert!(boundary_blending_rows::build(&source, &faces, &[], &invalid).is_err());
        }
        let plan = boundary_blending_rows::build(&source, &faces, &[], &params).unwrap();
        assert_eq!(plan.vertex_roles["controls"].len(), 4);
        assert_eq!(plan.vertex_roles["row_0_depth_1"].len(), 2);
        assert_eq!(plan.topology.faces, source.faces);
        assert_eq!(plan.topology.edges, source.edges);
        assert_eq!(plan.topology.game_attributes, source.game_attributes);
        for (&v, point) in &source.vertices {
            if !plan.vertex_roles["controls"].contains(&v) {
                assert_eq!(plan.topology.vertices[&v], *point);
            }
        }
        for i in 0..2 {
            let a = plan.topology.vertices[&plan.vertex_roles["row_0_depth_0"][i]];
            let b = plan.topology.vertices[&plan.vertex_roles["row_0_depth_1"][i]];
            let d = sub(b, a);
            assert!((dot(d, d).sqrt() - params.rows[0].spacing[1][i]).abs() < 1e-6);
        }
        assert!(
            boundary_blending_rows::build(
                &source,
                &faces,
                &[plan.vertex_roles["row_0_depth_1"][0]],
                &params
            )
            .is_err()
        );
        let mut changed = params.clone();
        changed.rows[0].spacing[1][0] *= 0.98;
        let alternate = boundary_blending_rows::build(&source, &faces, &[], &changed).unwrap();
        assert_ne!(
            alternate.topology.vertices[&plan.vertex_roles["row_0_depth_1"][0]],
            plan.topology.vertices[&plan.vertex_roles["row_0_depth_1"][0]]
        );
        let mut authored = params.clone();
        for direction in &mut authored.rows[0].directions {
            direction[2] += 0.03;
        }
        authored.rows[0].slope_falloff = 0.;
        let flat = boundary_blending_rows::build(&source, &faces, &[], &authored).unwrap();
        authored.rows[0].slope_falloff = 1.;
        let continued = boundary_blending_rows::build(&source, &faces, &[], &authored).unwrap();
        assert_ne!(
            flat.topology.vertices[&plan.vertex_roles["row_0_depth_1"][0]],
            continued.topology.vertices[&plan.vertex_roles["row_0_depth_1"][0]]
        );
        params.rows.push(params.rows[0].clone());
        assert!(boundary_blending_rows::build(&source, &faces, &[], &params).is_err());
        params.rows.pop();
        params.rows[0].spacing = vec![p.rows[0].spacing.clone(); 4];
        assert!(boundary_blending_rows::build(&source, &faces, &[], &params).is_err());
    }

    #[test]
    fn strict_serde_retains_authored_f64() {
        let (_, _, mut p) = fixture();
        p.rows[0].spacing[0] = 1.00000000000003;
        let mut value = serde_json::to_value(&p).unwrap();
        assert_eq!(serde_json::from_value::<Params>(value.clone()).unwrap(), p);
        value
            .as_object_mut()
            .unwrap()
            .insert("unexpected".into(), serde_json::json!(true));
        assert!(serde_json::from_value::<Params>(value).is_err());
    }
}
