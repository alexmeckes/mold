//! Generated multi-sector quad disks with fixed-boundary harmonic placement.
//! This bounded family has one central pole and three through five grid sectors.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub boundary_anchor: [f32; 3],
    pub anchor_tolerance: f32,
    pub projection_normal: [f32; 3],
    /// Three through five radial edge counts, each 1..8. Sector i is a
    /// spoke_lengths[i] by spoke_lengths[(i+1)%m] rectangular quad grid.
    /// Its outer boundary consumes the sum of those two counts.
    pub spoke_lengths: Vec<u32>,
    /// Optional hard position of the central pole. Reference projection applies
    /// to free interior vertices only; this guide and the boundary stay exact.
    #[serde(default)]
    pub center: Option<[f32; 3]>,
    pub iterations: u32,
    /// Fresh represented graph residual divided by minimum boundary edge length.
    pub tolerance: f32,
    pub material: u32,
    #[serde(default)]
    pub reference: Option<character_topology::ReferenceSurface>,
}

pub fn build(
    source: &PolyMesh,
    edges: &[EdgeId],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    let m = params.spoke_lengths.len();
    if !(3..=5).contains(&m)
        || params.spoke_lengths.iter().any(|r| !(1..=8).contains(r))
        || !(1..=4096).contains(&params.iterations)
        || !params.tolerance.is_finite()
        || params.tolerance <= 0.
        || params.tolerance > 1.
        || !params.anchor_tolerance.is_finite()
        || params.anchor_tolerance <= 0.
        || params
            .boundary_anchor
            .iter()
            .chain(&params.projection_normal)
            .chain(params.center.iter().flatten())
            .any(|x| !x.is_finite())
    {
        return Err(invalid(
            "guided irregular fill requires 3..5 spoke lengths in 1..8, finite guides/normal, positive anchor tolerance, iterations 1..4096 and tolerance (0,1]",
        ));
    }
    let radii = params
        .spoke_lengths
        .iter()
        .map(|&r| r as usize)
        .collect::<Vec<_>>();
    let boundary_count = 2 * radii.iter().sum::<usize>();
    let face_count = (0..m).map(|i| radii[i] * radii[(i + 1) % m]).sum::<usize>();
    let interior_count = 1 + face_count - boundary_count / 2;
    if !(6..=64).contains(&boundary_count)
        || edges.len() != boundary_count
        || edges.iter().collect::<BTreeSet<_>>().len() != edges.len()
        || face_count > 64
        || interior_count > 64
    {
        return Err(unsupported(
            "guided irregular fill requires distinct boundary edges, boundary count twice the sum of spoke lengths, at most 64 boundary vertices, 64 quads and 64 interior vertices",
        ));
    }
    if source.edges.len() > 32768
        || source.faces.len().saturating_add(face_count) > 4096
        || source.vertices.len().saturating_add(interior_count) > 16384
    {
        return Err(unsupported(
            "guided irregular fill exceeds source/output topology budgets",
        ));
    }
    let normal = params.projection_normal.map(f64::from);
    if (dot(normal, normal).sqrt() - 1.).abs() > 1e-4 {
        return Err(invalid(
            "guided irregular fill requires an explicit unit projection normal",
        ));
    }
    boundary_extrude::source_budget(source)?;
    let boundary = ordered_boundary(source, edges, params)?;
    let (quads, count) = layout(&radii, boundary_count);
    debug_assert_eq!(count, boundary_count + interior_count);
    let mut neighbors = vec![BTreeSet::new(); count];
    for q in &quads {
        for k in 0..4 {
            let (a, b) = (q[k] as usize, q[(k + 1) % 4] as usize);
            neighbors[a].insert(b);
            neighbors[b].insert(a);
        }
    }
    let mut points = boundary
        .iter()
        .map(|v| source.vertices[v].map(f64::from))
        .collect::<Vec<_>>();
    let distance =
        |a: [f64; 3], b: [f64; 3]| (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt();
    let scale = (0..boundary_count)
        .map(|i| distance(points[i], points[(i + 1) % boundary_count]))
        .fold(f64::INFINITY, f64::min);
    if !scale.is_finite() || scale <= 0. {
        return Err(invalid("guided irregular fill has invalid boundary scale"));
    }
    for &p in &points {
        boundary_extrude::represented(p, scale)?;
    }
    let centroid =
        std::array::from_fn(|k| points.iter().map(|p| p[k]).sum::<f64>() / boundary_count as f64);
    points.extend(std::iter::repeat_n(centroid, interior_count));
    if let Some(center) = params.center {
        points[boundary_count] = center.map(f64::from);
        boundary_extrude::represented(points[boundary_count], scale)?;
    }
    let free_start = boundary_count + usize::from(params.center.is_some());
    if free_start == count
        && let Some(reference) = &params.reference
    {
        // A reference still has to satisfy its contract when there are no
        // free samples. Validate with a witness on the selected reference,
        // without constraining or projecting the authored hard center.
        let target = character_topology::filtered_reference(reference)?;
        let point = *target
            .vertices
            .values()
            .next()
            .ok_or_else(|| invalid("guided irregular fill reference has no vertices"))?;
        conform::inspect_projection(
            &target,
            &[point],
            &conform::Projection::Nearest,
            reference.max_distance,
            conform::NormalPolicy::HitTriangle,
            conform::AmbiguityPolicy::Canonical,
        )?;
    }
    let update = |points: &[[f64; 3]]| -> Result<Vec<[f64; 3]>, ModelError> {
        let next = (free_start..count)
            .map(|i| {
                std::array::from_fn(|k| {
                    neighbors[i].iter().map(|&j| points[j][k]).sum::<f64>()
                        / neighbors[i].len() as f64
                })
            })
            .collect::<Vec<[f64; 3]>>();
        if next.is_empty() {
            return Ok(next);
        }
        if let Some(reference) = &params.reference {
            // Check conversion before projecting; never silently round an
            // unresolved solver update onto a different reference component.
            let represented = next
                .iter()
                .map(|&p| boundary_extrude::represented(p, scale))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(character_topology::project(reference, &represented)?
                .into_iter()
                .map(|p| p.map(f64::from))
                .collect())
        } else {
            Ok(next)
        }
    };
    let residual = |next: &[[f64; 3]], points: &[[f64; 3]]| {
        next.iter()
            .zip(&points[free_start..])
            .map(|(&a, &b)| distance(a, b))
            .fold(0., f64::max)
            / scale
    };
    let mut converged = false;
    for _ in 0..params.iterations {
        let next = update(&points)?;
        let error = residual(&next, &points);
        points[free_start..].copy_from_slice(&next);
        if error.is_finite() && error <= f64::from(params.tolerance) {
            converged = true;
            break;
        }
    }
    if !converged {
        return Err(unsupported(
            "guided irregular fill did not converge within iterations",
        ));
    }
    // Audit the f64 intent at the output feature scale before a conversion can
    // erase solver movement. Both quad diagonals give a conservative bound;
    // the authored publication gate subsequently chooses a supported diagonal.
    let mut feature = scale;
    for q in &quads {
        for i in 0..4 {
            let p = points[q[i] as usize];
            let previous = points[q[(i + 3) % 4] as usize];
            let next = points[q[(i + 1) % 4] as usize];
            let a: [f64; 3] = std::array::from_fn(|k| p[k] - previous[k]);
            let b: [f64; 3] = std::array::from_fn(|k| next[k] - p[k]);
            if dot(cross(a, b), normal) <= dot(a, a).sqrt() * dot(b, b).sqrt() * 1e-8 {
                return Err(unsupported(
                    "guided irregular fill requires strictly convex f64 target corners in its positive projection frame",
                ));
            }
        }
        for triangle in [[0, 1, 2], [0, 2, 3], [0, 1, 3], [1, 2, 3]] {
            let p = triangle.map(|k| points[q[k] as usize]);
            let a: [f64; 3] = std::array::from_fn(|k| p[1][k] - p[0][k]);
            let b: [f64; 3] = std::array::from_fn(|k| p[2][k] - p[0][k]);
            let n = cross(a, b);
            let area = dot(n, n).sqrt();
            for k in 0..3 {
                let length = distance(p[k], p[(k + 1) % 3]);
                feature = feature.min(length).min(area / length);
            }
        }
    }
    if !feature.is_finite() || feature <= 0. {
        return Err(unsupported(
            "guided irregular fill has collapsed target triangles",
        ));
    }
    for &p in &points {
        boundary_extrude::represented(p, feature)?;
    }
    let precise = points[boundary_count..].to_vec();
    let interior = precise
        .iter()
        .map(|&p| boundary_extrude::represented(p, feature))
        .collect::<Result<Vec<_>, _>>()?;
    for (p, q) in points[boundary_count..].iter_mut().zip(&interior) {
        *p = q.map(f64::from);
    }
    let error = residual(&update(&points)?, &points);
    if !error.is_finite() || error > f64::from(params.tolerance) {
        return Err(unsupported(
            "guided irregular fill represented output fails fixed-point tolerance",
        ));
    }
    // The authored engine is also the publication gate for generated topology:
    // strict projected convexity, disk/valence, exact source fields, triangle
    // winding, channel policy, precision and full spatial contact validation.
    let mut plan = irregular_quad_fill::build(
        source,
        edges,
        &irregular_quad_fill::IrregularQuadFillPatch {
            boundary_anchor: params.boundary_anchor,
            anchor_tolerance: params.anchor_tolerance,
            projection_normal: params.projection_normal,
            interior_points: interior,
            topology: quad_junction::QuadJunctionTopology::Authored { quads },
            material: params.material,
            reference: None,
        },
    )?;
    let ids = plan.vertex_roles["interior"].clone();
    let targets = ids.iter().copied().zip(precise).collect::<BTreeMap<_, _>>();
    boundary_resample::audit(&plan.topology, &targets, &plan.output_roles["fill"])?;
    plan.vertex_roles.insert("center".into(), vec![ids[0]]);
    let poles_4 = ids
        .into_iter()
        .filter(|id| {
            plan.topology
                .edges
                .values()
                .filter(|e| e.vertices.contains(id))
                .count()
                == 4
        })
        .collect();
    plan.vertex_roles.insert("poles_4".into(), poles_4);
    Ok(plan)
}

fn ordered_boundary(
    source: &PolyMesh,
    edges: &[EdgeId],
    params: &Params,
) -> Result<Vec<VertexId>, ModelError> {
    let selected = edges
        .iter()
        .map(|id| {
            source
                .edges
                .get(id)
                .map(|e| key(e.vertices))
                .ok_or_else(|| invalid("guided irregular fill requires live boundary edges"))
        })
        .collect::<Result<BTreeSet<_>, _>>()?;
    let mut incidence = BTreeMap::<[VertexId; 2], Vec<(VertexId, VertexId)>>::new();
    for face in source.faces.values() {
        for (i, j) in face.boundary_corner_pairs()? {
            let (a, b) = (face.vertices[i], face.vertices[j]);
            if selected.contains(&key([a, b])) {
                incidence.entry(key([a, b])).or_default().push((a, b));
            }
        }
    }
    let mut next = BTreeMap::new();
    let mut previous = BTreeSet::new();
    for pair in selected {
        let Some(incident) = incidence.get(&pair) else {
            return Err(invalid("guided irregular fill boundary edge has no owner"));
        };
        let [(a, b)] = incident.as_slice() else {
            return Err(unsupported(
                "guided irregular fill requires one owner per boundary edge",
            ));
        };
        if next.insert(*b, *a).is_some() || !previous.insert(*a) {
            return Err(unsupported(
                "guided irregular fill rejects branching or mixed winding",
            ));
        }
    }
    let matches = next
        .keys()
        .filter(|v| {
            let d = sub(source.vertices[v], params.boundary_anchor);
            dot(d, d) <= f64::from(params.anchor_tolerance).powi(2)
        })
        .copied()
        .collect::<Vec<_>>();
    let [start] = matches.as_slice() else {
        return Err(invalid(
            "guided irregular fill anchor must identify exactly one boundary vertex within tolerance",
        ));
    };
    let mut boundary = vec![];
    let mut cursor = *start;
    while let Some(b) = next.remove(&cursor) {
        boundary.push(cursor);
        cursor = b;
    }
    if !next.is_empty() || cursor != *start || boundary.len() != edges.len() {
        return Err(unsupported(
            "guided irregular fill requires one simple connected closed boundary",
        ));
    }
    Ok(boundary)
}

/// Boundary c_i -> outer corner -> c_(i+1) consumes r_(i+1)+r_i
/// samples. Shared spokes connect c_i to the single center. Local indices
/// always place the center first, then spoke and sector interiors.
fn layout(radii: &[usize], boundary_count: usize) -> (Vec<[u32; 4]>, usize) {
    let m = radii.len();
    let mut count = boundary_count + 1;
    let center = boundary_count;
    let mut start = 0;
    let mut starts = vec![];
    let mut spokes = vec![];
    for i in 0..m {
        starts.push(start);
        let mut spoke = vec![center];
        for _ in 1..radii[i] {
            spoke.push(count);
            count += 1;
        }
        spoke.push(start);
        spokes.push(spoke);
        start += radii[i] + radii[(i + 1) % m];
    }
    let mut quads = vec![];
    for i in 0..m {
        let (w, h) = (radii[i], radii[(i + 1) % m]);
        let mut grid = vec![vec![0; h + 1]; w + 1];
        for (x, column) in grid.iter_mut().enumerate() {
            for (y, index) in column.iter_mut().enumerate() {
                *index = if y == 0 {
                    spokes[i][x]
                } else if x == 0 {
                    spokes[(i + 1) % m][y]
                } else if x == w {
                    (starts[i] + y) % boundary_count
                } else if y == h {
                    (starts[i] + h + w - x) % boundary_count
                } else {
                    let id = count;
                    count += 1;
                    id
                };
            }
        }
        for columns in grid.windows(2) {
            for (left, right) in columns[0].windows(2).zip(columns[1].windows(2)) {
                quads.push([
                    left[0] as u32,
                    right[0] as u32,
                    right[1] as u32,
                    left[1] as u32,
                ]);
            }
        }
    }
    (quads, count)
}
