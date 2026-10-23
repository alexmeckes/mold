//! Remove one closed interior support row with an exact PL surface-error certificate.
use super::*;
use num_rational::BigRational as R;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    /// Maximum world-space distance under the certified piecewise-linear correspondence.
    pub max_surface_error: f64,
}

struct Segment {
    parents: [FaceId; 2],
    vertices: [VertexId; 4],
    middle: [VertexId; 2],
}

/// Replace the two regular quad rows adjacent to one closed internal edge loop.
/// The two outer rings retain their exact identities, positions and corner fields.
pub fn build(
    source: &PolyMesh,
    edges: &[EdgeId],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    if !(4..=64).contains(&edges.len())
        || edges.iter().collect::<BTreeSet<_>>().len() != edges.len()
        || !params.max_surface_error.is_finite()
        || params.max_surface_error < 0.
    {
        return Err(invalid(
            "quad strip removal requires 4..64 distinct loop edges and finite nonnegative max_surface_error",
        ));
    }
    if source.edges.len() > 32768 {
        return Err(unsupported("quad strip removal source exceeds 32768 edges"));
    }
    boundary_extrude::source_budget(source)?;
    let mut incidence = BTreeMap::<[VertexId; 2], Vec<(FaceId, usize)>>::new();
    for (&id, f) in &source.faces {
        for (i, j) in f.boundary_corner_pairs()? {
            incidence
                .entry(key([f.vertices[i], f.vertices[j]]))
                .or_default()
                .push((id, i));
        }
    }
    let mut neighbors = BTreeMap::<VertexId, BTreeSet<VertexId>>::new();
    for id in edges {
        let e = source
            .edges
            .get(id)
            .ok_or_else(|| invalid("missing quad strip removal edge"))?;
        let [a, b] = e.vertices;
        if incidence[&key(e.vertices)].len() != 2 {
            return Err(unsupported("quad strip removal requires an internal loop"));
        }
        neighbors.entry(a).or_default().insert(b);
        neighbors.entry(b).or_default().insert(a);
    }
    if neighbors.len() != edges.len() || neighbors.values().any(|n| n.len() != 2) {
        return Err(invalid(
            "quad strip removal requires a simple closed nonbranching loop",
        ));
    }
    let seed = *neighbors.first_key_value().unwrap().0;
    let mut ring = vec![seed];
    let mut previous = seed;
    let mut current = *neighbors[&seed].first().unwrap();
    while current != seed && ring.len() <= edges.len() {
        ring.push(current);
        let next = *neighbors[&current]
            .iter()
            .find(|&&v| v != previous)
            .unwrap();
        previous = current;
        current = next;
    }
    if ring.len() != edges.len() || current != seed {
        return Err(invalid(
            "quad strip removal selection must contain exactly one closed loop",
        ));
    }
    let n = ring.len();
    let mut segments = Vec::new();
    let mut parents = BTreeSet::new();
    for i in 0..n {
        let [a, b] = [ring[i], ring[(i + 1) % n]];
        let mut sides = [None, None];
        for &(id, j) in &incidence[&key([a, b])] {
            let f = &source.faces[&id];
            if f.vertices.len() != 4 || !f.hole_starts.is_empty() || !parents.insert(id) {
                return Err(unsupported(
                    "quad strip removal requires two distinct regular quad rows",
                ));
            }
            let forward = f.vertices[j] == a;
            let slot = usize::from(!forward);
            if sides[slot].replace((id, j)).is_some() {
                return Err(unsupported(
                    "quad strip removal requires consistently oriented rows",
                ));
            }
        }
        let (left, j) =
            sides[0].ok_or_else(|| unsupported("quad strip removal requires oriented rows"))?;
        let (right, k) =
            sides[1].ok_or_else(|| unsupported("quad strip removal requires oriented rows"))?;
        let l = &source.faces[&left].vertices;
        let r = &source.faces[&right].vertices;
        segments.push(Segment {
            parents: [left, right],
            // Same winding as the source quads: A_i, B_i, B_next, A_next.
            vertices: [
                l[(j + 3) % 4],
                r[(k + 2) % 4],
                r[(k + 3) % 4],
                l[(j + 2) % 4],
            ],
            middle: [a, b],
        });
    }
    let outer = segments
        .iter()
        .flat_map(|s| [s.vertices[0], s.vertices[1]])
        .collect::<BTreeSet<_>>();
    let middle = ring.iter().copied().collect::<BTreeSet<_>>();
    if outer.len() != 2 * n
        || !outer.is_disjoint(&middle)
        || (0..n).any(|i| {
            segments[i].vertices[3] != segments[(i + 1) % n].vertices[0]
                || segments[i].vertices[2] != segments[(i + 1) % n].vertices[1]
        })
    {
        return Err(unsupported(
            "quad strip removal requires three disjoint simple rings with regular rails",
        ));
    }
    if source
        .faces
        .iter()
        .any(|(id, f)| !parents.contains(id) && f.vertices.iter().any(|v| middle.contains(v)))
    {
        return Err(unsupported(
            "quad strip removal middle vertices cannot attach outside the two rows",
        ));
    }
    if source
        .edges
        .values()
        .any(|e| e.vertices.iter().any(|v| middle.contains(v)) && (e.seam || e.crease > 0.))
    {
        return Err(unsupported(
            "quad strip removal cannot retire a seam or creased edge",
        ));
    }
    for s in &segments {
        if source
            .edges
            .values()
            .any(|e| key(e.vertices) == key([s.vertices[0], s.vertices[1]]))
        {
            return Err(unsupported(
                "quad strip removal replacement rails must not already exist",
            ));
        }
    }
    // Retired edges must not conceal a corner-field discontinuity. Existing
    // discontinuities along the retained outer loops remain per-corner fields.
    for (pair, owners) in &incidence {
        if pair.iter().any(|v| middle.contains(v)) {
            if owners.len() != 2 {
                return Err(unsupported(
                    "quad strip removal requires closed regular middle neighborhoods",
                ));
            }
            coherent(source, owners[0].0, owners[1].0, pair)?;
        }
    }
    let limit = R::from_float(params.max_surface_error).unwrap();
    let limit2 = &limit * &limit;
    let mut mesh = source.clone();
    let mut created = vec![];
    let mut provenance = BTreeMap::new();
    for s in &segments {
        let parent = &source.faces[&s.parents[0]];
        let other = &source.faces[&s.parents[1]];
        let corners = [
            (
                s.parents[0],
                parent
                    .vertices
                    .iter()
                    .position(|v| *v == s.vertices[0])
                    .unwrap(),
            ),
            (
                s.parents[1],
                other
                    .vertices
                    .iter()
                    .position(|v| *v == s.vertices[1])
                    .unwrap(),
            ),
            (
                s.parents[1],
                other
                    .vertices
                    .iter()
                    .position(|v| *v == s.vertices[2])
                    .unwrap(),
            ),
            (
                s.parents[0],
                parent
                    .vertices
                    .iter()
                    .position(|v| *v == s.vertices[3])
                    .unwrap(),
            ),
        ];
        let id = add_face(
            &mut mesh,
            s.vertices.to_vec(),
            corners
                .iter()
                .map(|&(f, i)| source.faces[&f].corner_uvs[i])
                .collect(),
            parent.material,
        )?;
        mesh.faces.get_mut(&id).unwrap().shading = parent.shading;
        let mut best = None;
        for diagonal in [QuadDiagonal::ZeroTwo, QuadDiagonal::OneThree] {
            mesh.faces.get_mut(&id).unwrap().quad_diagonal = Some(diagonal);
            if face_triangles(&mesh, &mesh.faces[&id]).is_err() {
                continue;
            }
            let bound = error_squared(source, s, diagonal)?;
            if best.as_ref().is_none_or(|(_, old)| bound < *old) {
                best = Some((diagonal, bound));
            }
        }
        let (diagonal, bound) = best.ok_or_else(|| {
            unsupported("quad strip removal cannot form an unfolded replacement quad")
        })?;
        if bound > limit2 {
            return Err(unsupported(
                "quad strip removal certified piecewise-linear surface error exceeds max_surface_error",
            ));
        }
        mesh.faces.get_mut(&id).unwrap().quad_diagonal = Some(diagonal);
        if source.game_attributes.uv1.contains_key(&s.parents[0]) {
            mesh.game_attributes.uv1.insert(
                id,
                corners
                    .iter()
                    .map(|&(f, i)| source.game_attributes.uv1[&f][i])
                    .collect(),
            );
        }
        if source.game_attributes.colors.contains_key(&s.parents[0]) {
            mesh.game_attributes.colors.insert(
                id,
                corners
                    .iter()
                    .map(|&(f, i)| source.game_attributes.colors[&f][i])
                    .collect(),
            );
        }
        provenance.insert(id, s.parents.to_vec());
        created.push(id);
    }
    // Audit both retained and retired operands against the final local feature.
    quad_transition_bridge::audit(&mesh, &BTreeMap::new(), &created)?;
    let feature = minimum_altitude(&mesh, &created)?;
    for v in &ring {
        boundary_extrude::represented(source.vertices[v].map(f64::from), feature)?;
    }
    for id in &parents {
        mesh.faces.remove(id);
        mesh.game_attributes.uv1.remove(id);
        mesh.game_attributes.colors.remove(id);
    }
    for v in &ring {
        mesh.vertices.remove(v);
    }
    rebuild_edges(&mut mesh)?;
    let mut p = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([("faces".into(), created.clone()), ("strip".into(), created)]),
        provenance,
    )?;
    let a = segments.iter().map(|s| s.vertices[0]).collect::<Vec<_>>();
    let b = segments.iter().map(|s| s.vertices[1]).collect::<Vec<_>>();
    p.vertex_roles.insert("boundary_a".into(), a.clone());
    p.vertex_roles.insert("boundary_b".into(), b.clone());
    p.vertex_roles
        .insert("boundary".into(), a.iter().chain(&b).copied().collect());
    let boundary_keys = |ring: &[VertexId]| {
        (0..n)
            .map(|i| key([ring[i], ring[(i + 1) % n]]))
            .collect::<BTreeSet<_>>()
    };
    let ak = boundary_keys(&a);
    let bk = boundary_keys(&b);
    boundary_extrude::install_edge_role(&mut p, "boundary_a", &ak);
    boundary_extrude::install_edge_role(&mut p, "boundary_b", &bk);
    boundary_extrude::install_edge_role(&mut p, "boundary", &ak.union(&bk).copied().collect());
    boundary_extrude::install_edge_role(
        &mut p,
        "rails",
        &segments
            .iter()
            .map(|s| key([s.vertices[0], s.vertices[1]]))
            .collect(),
    );
    Ok(p)
}

fn coherent(
    source: &PolyMesh,
    a: FaceId,
    b: FaceId,
    edge: &[VertexId; 2],
) -> Result<(), ModelError> {
    let x = &source.faces[&a];
    let y = &source.faces[&b];
    if x.material != y.material
        || x.shading != y.shading
        || source.game_attributes.uv1.contains_key(&a)
            != source.game_attributes.uv1.contains_key(&b)
        || source.game_attributes.colors.contains_key(&a)
            != source.game_attributes.colors.contains_key(&b)
    {
        return Err(unsupported(
            "quad strip removal requires matching material/shading and all-or-none UV1/colors across retired edges",
        ));
    }
    for v in edge {
        let i = x.vertices.iter().position(|w| w == v).unwrap();
        let j = y.vertices.iter().position(|w| w == v).unwrap();
        if x.corner_uvs[i] != y.corner_uvs[j]
            || source
                .game_attributes
                .uv1
                .get(&a)
                .is_some_and(|values| values[i] != source.game_attributes.uv1[&b][j])
            || source
                .game_attributes
                .colors
                .get(&a)
                .is_some_and(|values| values[i] != source.game_attributes.colors[&b][j])
        {
            return Err(unsupported(
                "quad strip removal cannot retire a UV/color discontinuity",
            ));
        }
    }
    Ok(())
}

fn minimum_altitude(mesh: &PolyMesh, faces: &[FaceId]) -> Result<f64, ModelError> {
    let mut feature = f64::INFINITY;
    for id in faces {
        let f = &mesh.faces[id];
        for t in face_triangles(mesh, f)? {
            let p = t.map(|i| mesh.vertices[&f.vertices[i]]);
            let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
            for i in 0..3 {
                let d = sub(p[i], p[(i + 1) % 3]);
                feature = feature.min(dot(n, n).sqrt() / dot(d, d).sqrt());
            }
        }
    }
    Ok(feature)
}

type P2 = [R; 2];
type P3 = [R; 3];
fn zero() -> R {
    R::from_integer(0.into())
}
fn one() -> R {
    R::from_integer(1.into())
}
fn cross2(a: &P2, b: &P2, c: &P2) -> R {
    (&b[0] - &a[0]) * (&c[1] - &a[1]) - (&b[1] - &a[1]) * (&c[0] - &a[0])
}
fn mix<const N: usize>(a: &[R; N], b: &[R; N], t: &R) -> [R; N] {
    std::array::from_fn(|k| &a[k] + (&b[k] - &a[k]) * t)
}
fn sample(domain: &[P2; 3], positions: &[P3; 3], p: &P2) -> P3 {
    let area = cross2(&domain[0], &domain[1], &domain[2]);
    let b = cross2(&domain[0], p, &domain[2]) / &area;
    let c = cross2(&domain[0], &domain[1], p) / area;
    std::array::from_fn(|k| {
        &positions[0][k]
            + (&positions[1][k] - &positions[0][k]) * &b
            + (&positions[2][k] - &positions[0][k]) * &c
    })
}
fn clip(mut polygon: Vec<P2>, triangle: &[P2; 3]) -> Vec<P2> {
    let orientation = if cross2(&triangle[0], &triangle[1], &triangle[2]) > zero() {
        one()
    } else {
        -one()
    };
    for i in 0..3 {
        let input = std::mem::take(&mut polygon);
        if input.is_empty() {
            break;
        }
        let a = &triangle[i];
        let b = &triangle[(i + 1) % 3];
        for j in 0..input.len() {
            let p = &input[j];
            let q = &input[(j + 1) % input.len()];
            let dp = cross2(a, b, p) * &orientation;
            let dq = cross2(a, b, q) * &orientation;
            if dp >= zero() {
                polygon.push(p.clone());
            }
            if (dp < zero() && dq > zero()) || (dp > zero() && dq < zero()) {
                let t = &dp / (&dp - dq);
                polygon.push(mix(p, q, &t));
            }
        }
    }
    polygon
}

/// Both source rows and replacement triangulate a common convex domain. On each
/// exact triangle-overlay polygon their 3D difference is affine, so its maximum
/// norm occurs at a polygon vertex. The resulting correspondence covers both
/// surfaces; consequently its maximum bounds the bidirectional Hausdorff distance.
fn error_squared(source: &PolyMesh, s: &Segment, diagonal: QuadDiagonal) -> Result<R, ModelError> {
    let positions = s.vertices.map(|v| source.vertices[&v]);
    let n = cross(
        sub(positions[1], positions[0]),
        sub(positions[2], positions[0]),
    );
    let m = cross(
        sub(positions[2], positions[0]),
        sub(positions[3], positions[0]),
    );
    let drop = (0..3)
        .max_by(|&i, &j| (n[i] + m[i]).abs().total_cmp(&(n[j] + m[j]).abs()))
        .unwrap();
    let axes = match drop {
        0 => [1, 2],
        1 => [2, 0],
        _ => [0, 1],
    };
    let exact = |v: VertexId| source.vertices[&v].map(|x| R::from_float(f64::from(x)).unwrap());
    let outer = s.vertices.map(exact);
    let domain = outer.each_ref().map(|p| axes.map(|k| p[k].clone()));
    let sign = cross2(&domain[0], &domain[1], &domain[2]);
    if sign == zero()
        || (0..4).any(|i| {
            cross2(&domain[i], &domain[(i + 1) % 4], &domain[(i + 2) % 4]) * &sign <= zero()
        })
    {
        return Err(unsupported(
            "quad strip removal requires a strictly convex common projection per segment",
        ));
    }
    let middle = s.middle.map(exact);
    let rail_fraction = |a: &P3, b: &P3, p: &P3| -> Result<R, ModelError> {
        let d: P3 = std::array::from_fn(|k| &b[k] - &a[k]);
        let length = d.iter().map(|v| v * v).sum::<R>();
        if length == zero() {
            return Err(unsupported("quad strip removal has collapsed rails"));
        }
        let t = (0..3).map(|k| (&p[k] - &a[k]) * &d[k]).sum::<R>() / length;
        if t <= zero() || t >= one() {
            return Err(unsupported(
                "quad strip removal middle vertices must project strictly inside the replacement rails",
            ));
        }
        Ok(t)
    };
    let ta = rail_fraction(&outer[0], &outer[1], &middle[0])?;
    let tb = rail_fraction(&outer[3], &outer[2], &middle[1])?;
    let md = [
        mix(&domain[0], &domain[1], &ta),
        mix(&domain[3], &domain[2], &tb),
    ];
    let lookup = s
        .vertices
        .iter()
        .enumerate()
        .map(|(i, &v)| (v, (domain[i].clone(), outer[i].clone())))
        .chain(
            s.middle
                .iter()
                .enumerate()
                .map(|(i, &v)| (v, (md[i].clone(), middle[i].clone()))),
        )
        .collect::<BTreeMap<_, _>>();
    let targets = match diagonal {
        QuadDiagonal::ZeroTwo => [[0, 1, 2], [0, 2, 3]],
        QuadDiagonal::OneThree => [[0, 1, 3], [1, 2, 3]],
    };
    let mut maximum = zero();
    for id in s.parents {
        let f = &source.faces[&id];
        for triangle in face_triangles(source, f)? {
            let sd = triangle.map(|i| lookup[&f.vertices[i]].0.clone());
            let sp = triangle.map(|i| lookup[&f.vertices[i]].1.clone());
            if cross2(&sd[0], &sd[1], &sd[2]) * &sign <= zero() {
                return Err(unsupported(
                    "quad strip removal requires nondegenerate consistently parameterized source triangles",
                ));
            }
            for t in targets {
                let td = t.map(|i| domain[i].clone());
                let tp = t.map(|i| outer[i].clone());
                for p in clip(sd.to_vec(), &td) {
                    let a = sample(&sd, &sp, &p);
                    let b = sample(&td, &tp, &p);
                    let squared = (0..3)
                        .map(|k| {
                            let d = &a[k] - &b[k];
                            &d * &d
                        })
                        .sum::<R>();
                    maximum = maximum.max(squared);
                }
            }
        }
    }
    Ok(maximum)
}
