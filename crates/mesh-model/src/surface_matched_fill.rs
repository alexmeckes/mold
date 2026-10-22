//! Boundary-preserving spatial Coons patches with explicit projection orientation.
use super::*;
fn delta<T: Copy + Into<f64>>(a: [T; 3], b: [T; 3]) -> [f64; 3] {
    std::array::from_fn(|k| a[k].into() - b[k].into())
}

/// Four-sided fill with height-slope controls derived from adjacent boundary triangles.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SurfaceMatchedFillParameters {
    pub corners: [[f32; 3]; 4],
    pub anchor_tolerance: f32,
    /// Unit normal defining the positive, nonfolding projection.
    pub projection_normal: [f32; 3],
    /// Strength of the adjacent-surface slope correction, in 0..2.
    pub strength: f32,
    pub max_boundary_angle_radians: f32,
    pub material: u32,
}

pub(crate) fn build(
    source: &PolyMesh,
    edges: &[EdgeId],
    parameters: &SurfaceMatchedFillParameters,
) -> Result<OperationPlan, ModelError> {
    let SurfaceMatchedFillParameters {
        corners,
        anchor_tolerance,
        projection_normal,
        strength,
        max_boundary_angle_radians,
        material,
    } = parameters;
    surface_matched_bridge::angle_parameter(*max_boundary_angle_radians)?;
    if !strength.is_finite() || !(0. ..=2.).contains(strength) {
        return Err(invalid("surface matched fill requires strength in 0..2"));
    }
    if !(8..=256).contains(&edges.len())
        || edges.iter().collect::<BTreeSet<_>>().len() != edges.len()
        || !anchor_tolerance.is_finite()
        || *anchor_tolerance <= 0.
        || corners
            .iter()
            .flatten()
            .chain(projection_normal)
            .any(|v| !v.is_finite())
    {
        return Err(invalid(
            "surface matched fill requires 8..256 distinct edges and finite controls with positive anchor tolerance",
        ));
    }
    if source.edges.len() > 32768 {
        return Err(unsupported(
            "surface matched fill exceeds 32768 source edges",
        ));
    }
    // The maximum 64x64 grid is budgeted before expensive validation.
    if source.faces.len() + 4096 > 16384 || source.vertices.len() + 3969 > 65536 {
        return Err(unsupported(
            "surface matched fill exceeds generated topology budget",
        ));
    }
    let projection_length = dot(
        projection_normal.map(f64::from),
        projection_normal.map(f64::from),
    )
    .sqrt();
    if !projection_length.is_finite() || (projection_length - 1.).abs() > 1e-4 {
        return Err(invalid(
            "surface matched fill requires an explicit unit projection normal",
        ));
    }
    // All resource bounds precede expensive source geometry validation.
    boundary_extrude::source_budget(source)?;
    let selected = edges
        .iter()
        .map(|id| {
            source
                .edges
                .get(id)
                .map(|e| key(e.vertices))
                .ok_or_else(|| invalid("surface matched fill requires live edges"))
        })
        .collect::<Result<BTreeSet<_>, _>>()?;
    let mut incidence = BTreeMap::<[VertexId; 2], Vec<(FaceId, VertexId, VertexId)>>::new();
    for (&id, face) in &source.faces {
        for (i, j) in face.boundary_corner_pairs()? {
            let [a, b] = [face.vertices[i], face.vertices[j]];
            if selected.contains(&key([a, b])) {
                incidence.entry(key([a, b])).or_default().push((id, a, b));
            }
        }
    }
    let mut edge_owners = BTreeMap::new();
    let mut next = BTreeMap::new();
    let mut previous = BTreeMap::new();
    let mut owners = BTreeSet::new();
    for pair in &selected {
        let incident = incidence
            .get(pair)
            .ok_or_else(|| invalid("surface matched fill edge has no incident face"))?;
        if incident.len() != 1 {
            return Err(unsupported(
                "surface matched fill requires one incident face per boundary edge",
            ));
        }
        let (owner, a, b) = incident[0];
        edge_owners.insert(*pair, owner);
        // Fill winding opposes existing faces at every shared boundary edge.
        if next.insert(b, a).is_some() || previous.insert(a, b).is_some() {
            return Err(unsupported(
                "surface matched fill boundary branches or has mixed winding",
            ));
        }
        owners.insert(owner);
    }
    if next.keys().any(|v| !previous.contains_key(v)) {
        return Err(unsupported(
            "surface matched fill requires a closed boundary loop",
        ));
    }
    let uv1_owners = owners
        .iter()
        .filter(|f| source.game_attributes.uv1.contains_key(f))
        .count();
    let color_owners = owners
        .iter()
        .filter(|f| source.game_attributes.colors.contains_key(f))
        .count();
    if (uv1_owners != 0 && uv1_owners != owners.len())
        || (color_owners != 0 && color_owners != owners.len())
    {
        return Err(unsupported(
            "surface matched fill requires uniform UV1 and color channel presence across boundary owners",
        ));
    }
    let mut anchors = vec![];
    for anchor in corners {
        let matches = next
            .keys()
            .filter(|v| {
                let d = delta(source.vertices[v], *anchor);
                dot(d, d) <= f64::from(*anchor_tolerance).powi(2)
            })
            .copied()
            .collect::<Vec<_>>();
        if matches.len() != 1 {
            return Err(invalid(
                "surface matched fill corner anchor absent or ambiguous",
            ));
        }
        anchors.push(matches[0]);
    }
    if anchors.iter().collect::<BTreeSet<_>>().len() != 4 {
        return Err(invalid(
            "surface matched fill requires four distinct corner anchors",
        ));
    }
    let mut ring = vec![];
    let mut cursor = anchors[0];
    while let Some(b) = next.remove(&cursor) {
        ring.push(cursor);
        cursor = b;
    }
    if !next.is_empty() || cursor != anchors[0] {
        return Err(unsupported(
            "surface matched fill requires one simple connected boundary",
        ));
    }
    let indexes = anchors
        .iter()
        .map(|v| ring.iter().position(|q| q == v).unwrap())
        .collect::<Vec<_>>();
    if !(indexes[0] == 0 && indexes[1] < indexes[2] && indexes[2] < indexes[3]) {
        return Err(invalid(
            "surface matched fill corner anchors must follow fill winding",
        ));
    }
    let nx = indexes[1];
    let ny = indexes[2] - indexes[1];
    if !(2..=64).contains(&nx)
        || !(2..=64).contains(&ny)
        || indexes[3] - indexes[2] != nx
        || ring.len() - indexes[3] != ny
    {
        return Err(invalid(
            "surface matched fill requires opposite sides with equal counts and 2..64 segments per side",
        ));
    }
    let mut grid = vec![vec![ring[0]; nx + 1]; ny + 1];
    let mut k = 0;
    for value in grid[0].iter_mut().take(nx) {
        *value = ring[k];
        k += 1;
    }
    for row in grid.iter_mut().take(ny) {
        row[nx] = ring[k];
        k += 1;
    }
    for x in (1..=nx).rev() {
        grid[ny][x] = ring[k];
        k += 1;
    }
    for y in (1..=ny).rev() {
        grid[y][0] = ring[k];
        k += 1;
    }
    let corner_positions = anchors
        .iter()
        .map(|v| source.vertices[v].map(f64::from))
        .collect::<Vec<_>>();
    let origin = corner_positions[0];
    let normal = cross(
        delta(corner_positions[1], origin),
        delta(corner_positions[3], origin),
    );
    let length = dot(normal, normal).sqrt();
    if length <= 0. || !length.is_finite() {
        return Err(unsupported(
            "surface matched fill corner plane is unresolved",
        ));
    }
    let corner_normal = normal.map(|v| v / length);
    let normal = projection_normal.map(f64::from);
    if dot(corner_normal, normal) <= 0. {
        return Err(invalid(
            "surface matched fill projection opposes corner orientation",
        ));
    }
    let mut positions = vec![vec![[0.; 3]; nx + 1]; ny + 1];
    let mut operand_max = corners
        .iter()
        .flatten()
        .map(|v| f64::from(*v).abs())
        .fold(0., f64::max);
    for y in 0..=ny {
        for x in 0..=nx {
            if x == 0 || x == nx || y == 0 || y == ny {
                positions[y][x] = source.vertices[&grid[y][x]].map(f64::from);
                operand_max = positions[y][x]
                    .iter()
                    .map(|v| v.abs())
                    .fold(operand_max, f64::max);
                continue;
            }
            let u = x as f64 / nx as f64;
            let v = y as f64 / ny as f64;
            positions[y][x] = std::array::from_fn(|axis| {
                let terms = [
                    (1. - v) * f64::from(source.vertices[&grid[0][x]][axis]),
                    v * f64::from(source.vertices[&grid[ny][x]][axis]),
                    (1. - u) * f64::from(source.vertices[&grid[y][0]][axis]),
                    u * f64::from(source.vertices[&grid[y][nx]][axis]),
                    -(1. - u) * (1. - v) * corner_positions[0][axis],
                    -u * (1. - v) * corner_positions[1][axis],
                    -u * v * corner_positions[2][axis],
                    -(1. - u) * v * corner_positions[3][axis],
                ];
                operand_max = terms.iter().map(|v| v.abs()).fold(operand_max, f64::max);
                terms.into_iter().sum()
            });
        }
    }
    let baseline = positions.clone();
    // Each correction vanishes on all four sides. Squared transverse tapers
    // prevent one side's control from changing the other sides' derivatives.
    // The baseline is piecewise linear in each first cell, so its one-sided
    // derivative is the first-row difference times the number of intervals.
    // This supplies an interior shape proposal; the sampled collar below
    // enforces actual boundary triangle planes independently.
    let mut corrections = [
        vec![0.; nx + 1],
        vec![0.; ny + 1],
        vec![0.; nx + 1],
        vec![0.; ny + 1],
    ];
    for (side, side_corrections) in corrections.iter_mut().enumerate() {
        let count = if side % 2 == 0 { nx } else { ny };
        for (i, value) in side_corrections.iter_mut().enumerate().take(count).skip(1) {
            let (x, y, xi, yi) = match side {
                0 => (i, 0, i, 1),
                1 => (nx, i, nx - 1, i),
                2 => (i, ny, i, ny - 1),
                _ => (0, i, 1, i),
            };
            let adjacent = surface_matched_bridge::vertex_normal(source, grid[y][x], &edge_owners)?;
            let denominator = dot(adjacent, normal);
            if denominator < 1e-4 {
                return Err(unsupported(
                    "surface matched fill adjacent tangent planes must be positive nonvertical graphs in the projection",
                ));
            }
            let steps = if side % 2 == 0 { ny } else { nx };
            let derivative = delta(positions[yi][xi], positions[y][x]).map(|v| v * steps as f64);
            let t = i as f64 / count as f64;
            let taper = 16. * t * t * (1. - t).powi(2);
            let correction =
                -f64::from(*strength) * dot(derivative, adjacent) / denominator / taper;
            operand_max = operand_max.max(correction.abs());
            *value = correction;
        }
    }
    for y in 1..ny {
        for x in 1..nx {
            let u = x as f64 / nx as f64;
            let v = y as f64 / ny as f64;
            let tu = 16. * u * u * (1. - u).powi(2);
            let tv = 16. * v * v * (1. - v).powi(2);
            let height = tu
                * (corrections[0][x] * v * (1. - v).powi(2) + corrections[2][x] * (1. - v) * v * v)
                + tv * (corrections[1][y] * (1. - u) * u * u
                    + corrections[3][y] * u * (1. - u).powi(2));
            for k in 0..3 {
                positions[y][x][k] += height * normal[k];
            }
        }
    }
    // Project the sampled first interior collar onto the actual adjacent edge
    // triangle planes. Multiple planes at one collar sample contribute equal
    // targets; incompatible constraints are rejected by the final angle audit.
    // Corner diagonals must point from the boundary corner into the patch so
    // no immutable triangle made solely of boundary vertices masks a control.
    let diagonal = |x: usize, y: usize| {
        if (x == nx - 1 && y == 0) || (x == 0 && y == ny - 1) {
            QuadDiagonal::OneThree
        } else {
            QuadDiagonal::ZeroTwo
        }
    };
    let mut collar = BTreeMap::<(usize, usize), (f64, usize)>::new();
    for y in 0..ny {
        for x in 0..nx {
            let q = [(x, y), (x + 1, y), (x + 1, y + 1), (x, y + 1)];
            let triangles = if diagonal(x, y) == QuadDiagonal::ZeroTwo {
                [[0, 1, 2], [0, 2, 3]]
            } else {
                [[0, 1, 3], [1, 2, 3]]
            };
            for t in triangles {
                for i in 0..3 {
                    let (ax, ay) = q[t[i]];
                    let (bx, by) = q[t[(i + 1) % 3]];
                    let (cx, cy) = q[t[(i + 2) % 3]];
                    if cx == 0 || cx == nx || cy == 0 || cy == ny {
                        continue;
                    }
                    if !(ax == 0 || ax == nx || ay == 0 || ay == ny)
                        || !(bx == 0 || bx == nx || by == 0 || by == ny)
                    {
                        continue;
                    }
                    let pair = key([grid[ay][ax], grid[by][bx]]);
                    let Some(&owner) = edge_owners.get(&pair) else {
                        continue;
                    };
                    let adjacent = surface_matched_bridge::edge_normal(source, owner, pair)?;
                    let denominator = dot(adjacent, normal);
                    if denominator < 1e-4 {
                        return Err(unsupported(
                            "surface matched fill adjacent tangent planes must be positive nonvertical graphs in the projection",
                        ));
                    }
                    let shift =
                        -dot(delta(baseline[cy][cx], baseline[ay][ax]), adjacent) / denominator;
                    let entry = collar.entry((cx, cy)).or_default();
                    entry.0 += shift;
                    entry.1 += 1;
                    operand_max = operand_max.max(shift.abs());
                }
            }
        }
    }
    for ((x, y), (sum, count)) in collar {
        let shift = f64::from(*strength) * sum / count as f64;
        positions[y][x] = std::array::from_fn(|k| baseline[y][x][k] + normal[k] * shift);
    }
    let mut scale = f64::INFINITY;
    for y in 0..ny {
        for x in 0..nx {
            let q = [
                positions[y][x],
                positions[y][x + 1],
                positions[y + 1][x + 1],
                positions[y + 1][x],
            ];
            let triangles = if diagonal(x, y) == QuadDiagonal::ZeroTwo {
                [[q[0], q[1], q[2]], [q[0], q[2], q[3]]]
            } else {
                [[q[0], q[1], q[3]], [q[1], q[2], q[3]]]
            };
            for [a, b, c] in triangles {
                let ab = delta(b, a);
                let ac = delta(c, a);
                let bc = delta(c, b);
                let lengths = [dot(ab, ab).sqrt(), dot(ac, ac).sqrt(), dot(bc, bc).sqrt()];
                let area_vector = cross(ab, ac);
                let area = dot(area_vector, area_vector).sqrt();
                if !area.is_finite() || dot(area_vector, normal) <= 0. {
                    return Err(unsupported(
                        "surface matched fill folds, crosses or collapses in the anchor plane",
                    ));
                }
                for edge in lengths {
                    scale = scale.min(edge);
                }
                scale = scale.min(area / lengths.into_iter().fold(0., f64::max));
            }
        }
    }
    if !scale.is_finite() || scale <= 0. || operand_max > scale * 1e8 {
        return Err(unsupported(
            "surface matched fill operands exceed final edge/altitude conditioning bound",
        ));
    }
    for v in &ring {
        boundary_extrude::represented(source.vertices[v].map(f64::from), scale)?;
    }
    let mut mesh = source.clone();
    let mut interior = vec![];
    for y in 1..ny {
        for x in 1..nx {
            let id = add_vertex(
                &mut mesh,
                boundary_extrude::represented(positions[y][x], scale)?,
            )?;
            grid[y][x] = id;
            interior.push(id);
        }
    }
    let generate_uv1 = owners
        .iter()
        .any(|f| source.game_attributes.uv1.contains_key(f));
    let generate_colors = owners
        .iter()
        .any(|f| source.game_attributes.colors.contains_key(f));
    let mut faces = vec![];
    for y in 0..ny {
        for x in 0..nx {
            let vertices = vec![
                grid[y][x],
                grid[y][x + 1],
                grid[y + 1][x + 1],
                grid[y + 1][x],
            ];
            let uv = [[x, y], [x + 1, y], [x + 1, y + 1], [x, y + 1]]
                .map(|[u, v]| [u as f32 / nx as f32, v as f32 / ny as f32])
                .to_vec();
            let id = add_face(&mut mesh, vertices, uv.clone(), *material)?;
            mesh.faces.get_mut(&id).unwrap().quad_diagonal = Some(diagonal(x, y));
            // Rounding must not introduce a projected fold either.
            for t in face_triangles(&mesh, &mesh.faces[&id])? {
                let p = t.map(|i| mesh.vertices[&mesh.faces[&id].vertices[i]]);
                if dot(cross(delta(p[1], p[0]), delta(p[2], p[0])), normal) <= 0. {
                    return Err(unsupported(
                        "surface matched fill f32 representation folds a quad",
                    ));
                }
            }
            if generate_uv1 {
                mesh.game_attributes.uv1.insert(id, uv);
            }
            if generate_colors {
                mesh.game_attributes.colors.insert(id, vec![[1.; 4]; 4]);
            }
            faces.push(id);
        }
    }
    surface_matched_bridge::audit_boundary(
        source,
        &mesh,
        &faces,
        &edge_owners,
        *max_boundary_angle_radians,
    )?;
    rebuild_edges(&mut mesh)?;
    // The new patch is a separate generated chart; retain every source edge field.
    for edge in mesh.edges.values_mut() {
        if selected.contains(&key(edge.vertices)) {
            edge.seam = true;
        }
    }
    for (&id, edge) in &source.edges {
        mesh.edges.insert(id, edge.clone());
    }
    let ancestry = owners.into_iter().collect::<Vec<_>>();
    let provenance = faces.iter().map(|f| (*f, ancestry.clone())).collect();
    let mut plan = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([("fill".into(), faces)]),
        provenance,
    )?;
    boundary_extrude::install_edge_role(&mut plan, "boundary", &selected);
    plan.vertex_roles.insert("interior".into(), interior);
    Ok(plan)
}
