//! Generated bounded support rows across one-face-wide quad strips.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub start_anchor: [f32; 3],
    pub end_anchor: [f32; 3],
    pub anchor_tolerance: f32,
    pub max_distance: f32,
}

pub fn build(source: &PolyMesh, faces: &[FaceId], p: &Params) -> Result<OperationPlan, ModelError> {
    if !(3..=16).contains(&faces.len())
        || !p.anchor_tolerance.is_finite()
        || p.anchor_tolerance <= 0.
        || !p.max_distance.is_finite()
        || p.max_distance <= 0.
        || p.max_distance > 1e6
        || p.start_anchor
            .iter()
            .chain(&p.end_anchor)
            .any(|x| !x.is_finite())
    {
        return Err(invalid(
            "generated support row requires3..16 source quads and finite anchors with positive tolerance",
        ));
    }
    boundary_extrude::source_budget(source)?;
    if source.edges.len() > 32768 {
        return Err(unsupported("support row source exceeds32768 edges"));
    }
    let selected = select_faces(source, faces)?;
    if selected.len() != faces.len() {
        return Err(invalid("support strip source faces must be distinct"));
    }
    let polygons = selected
        .iter()
        .map(|id| {
            let f = &source.faces[id];
            if f.vertices.len() != 4 || !f.hole_starts.is_empty() {
                return Err(unsupported("support strip requires simple source quads"));
            }
            Ok(f.vertices.clone())
        })
        .collect::<Result<Vec<_>, _>>()?;
    let (mut boundary, _) = quad_junction::disk(&polygons, None)?;
    let n = faces.len();
    let vertices = polygons.iter().flatten().copied().collect::<BTreeSet<_>>();
    if boundary.len() != 2 * n + 2 || vertices.len() != boundary.len() {
        return Err(unsupported(
            "support source must be a one-face-wide strip with no interior vertices",
        ));
    }
    let mut neighbors: BTreeMap<VertexId, BTreeSet<VertexId>> = BTreeMap::new();
    let mut owners: BTreeMap<[VertexId; 2], Vec<usize>> = BTreeMap::new();
    for (fi, q) in polygons.iter().enumerate() {
        for i in 0..4 {
            neighbors.entry(q[i]).or_default().insert(q[(i + 1) % 4]);
            neighbors.entry(q[(i + 1) % 4]).or_default().insert(q[i]);
            owners
                .entry(key([q[i], q[(i + 1) % 4]]))
                .or_default()
                .push(fi);
        }
    }
    let mut dual = vec![BTreeSet::new(); n];
    for parents in owners.values().filter(|p| p.len() == 2) {
        dual[parents[0]].insert(parents[1]);
        dual[parents[1]].insert(parents[0]);
    }
    if dual.iter().filter(|g| g.len() == 1).count() != 2
        || dual.iter().any(|g| g.is_empty() || g.len() > 2)
        || neighbors.values().filter(|g| g.len() == 2).count() != 4
        || neighbors.values().any(|g| !(2..=3).contains(&g.len()))
    {
        return Err(unsupported(
            "support source must be an unbranched regular quad strip",
        ));
    }
    let a = quad_support_rows::anchor(source, &vertices, p.start_anchor, p.anchor_tolerance)?;
    let b = quad_support_rows::anchor(source, &vertices, p.end_anchor, p.anchor_tolerance)?;
    let start = boundary.iter().position(|v| *v == a).unwrap();
    boundary.rotate_left(start);
    if a == b || boundary[n + 1] != b {
        return Err(invalid(
            "support row endpoints must divide the boundary into equal spans",
        ));
    }
    let path = |start: usize, direction: isize| {
        (0..=n + 1)
            .map(|i| {
                boundary[(start as isize + direction * i as isize)
                    .rem_euclid(boundary.len() as isize) as usize]
            })
            .collect::<Vec<_>>()
    };
    let direction = [-1isize, 1]
        .into_iter()
        .find(|&d| {
            let p = path(0, d);
            let q = path(n + 1, d);
            [p[1], p[2], q[1], q[2]]
                .iter()
                .all(|v| neighbors[v].len() == 2)
        })
        .ok_or_else(|| {
            unsupported(
                "support anchors must be one edge inward from opposite endcaps on opposite rails",
            )
        })?;
    let pside = path(0, direction);
    let qside = path(n + 1, direction);
    let index = |v| boundary.iter().position(|x| *x == v).unwrap() as u32;
    let a = index(a);
    let b = index(b);
    let pside = pside.into_iter().map(index).collect::<Vec<_>>();
    let qside = qside.into_iter().map(index).collect::<Vec<_>>();
    let u = |i| boundary.len() as u32 + i as u32;
    let mut quads = vec![[a, u(0), pside[2], pside[1]]];
    for i in 1..n - 1 {
        quads.push([u(i - 1), u(i), pside[i + 2], pside[i + 1]]);
    }
    quads.push([u(n - 2), u(n - 1), b, pside[n]]);
    quads.push([b, u(n - 1), qside[2], qside[1]]);
    for j in 1..n - 1 {
        quads.push([u(n - j), u(n - j - 1), qside[j + 2], qside[j + 1]]);
    }
    quads.push([u(1), u(0), a, qside[n]]);
    if direction == 1 {
        for q in &mut quads {
            *q = [q[0], q[3], q[2], q[1]];
        }
    }
    let mut graph = vec![BTreeSet::new(); boundary.len() + n];
    for q in &quads {
        for i in 0..4 {
            graph[q[i] as usize].insert(q[(i + 1) % 4] as usize);
            graph[q[(i + 1) % 4] as usize].insert(q[i] as usize);
        }
    }
    // Uniform graph Dirichlet system; deterministic dense elimination at n<=16.
    let mut matrix = vec![vec![0.; n]; n];
    let mut rhs = vec![[0.; 3]; n];
    for i in 0..n {
        matrix[i][i] = graph[boundary.len() + i].len() as f64;
        for &j in &graph[boundary.len() + i] {
            if j < boundary.len() {
                for (value, coordinate) in rhs[i].iter_mut().zip(source.vertices[&boundary[j]]) {
                    *value += f64::from(coordinate);
                }
            } else {
                matrix[i][j - boundary.len()] -= 1.;
            }
        }
    }
    for i in 0..n {
        let pivot = matrix[i][i];
        if !pivot.is_finite() || pivot <= 0. {
            return Err(unsupported("support harmonic system is singular"));
        }
        let pivot_row = matrix[i].clone();
        let pivot_rhs = rhs[i];
        for j in i + 1..n {
            let factor = matrix[j][i] / pivot;
            for (value, pivot_value) in matrix[j][i..].iter_mut().zip(&pivot_row[i..]) {
                *value -= factor * pivot_value;
            }
            for (value, pivot_value) in rhs[j].iter_mut().zip(pivot_rhs) {
                *value -= factor * pivot_value;
            }
        }
    }
    let mut precise = vec![[0.; 3]; n];
    for i in (0..n).rev() {
        for k in 0..3 {
            precise[i][k] = (rhs[i][k]
                - (i + 1..n)
                    .map(|j| matrix[i][j] * precise[j][k])
                    .sum::<f64>())
                / matrix[i][i];
        }
    }
    let scale = quad_support_rows::feature_scale(source, faces)?;
    let represented = precise
        .iter()
        .map(|&v| boundary_extrude::represented(v, scale))
        .collect::<Result<Vec<_>, _>>()?;
    let mut row = vec![source.vertices[&boundary[a as usize]]];
    row.extend(represented.iter().copied());
    row.push(source.vertices[&boundary[b as usize]]);
    let plan = partial_quad_strip_insert::build(
        source,
        faces,
        &partial_quad_strip_insert::Params {
            row,
            patch: quad_patch_replace::QuadPatchReplaceParams {
                boundary_anchor: p.start_anchor,
                anchor_tolerance: p.anchor_tolerance,
                interior_points: represented,
                topology: quad_junction::QuadJunctionTopology::Authored { quads },
                max_distance: p.max_distance,
                reference: None,
            },
            end_transitions: [vec![0], vec![n as u32]],
        },
    )?;
    let scale = scale.min(quad_support_rows::feature_scale(
        &plan.topology,
        &plan.output_roles["patch"],
    )?);
    for point in precise {
        boundary_extrude::represented(point, scale)?;
    }
    Ok(plan)
}
