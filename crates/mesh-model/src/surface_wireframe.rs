//! Connected faceted-surface grille with exact shared offset-plane junctions.
//! Aperture widths are measured in the original face planes. Each vertex fan
//! admits at most two distinct incident normals; arbitrary curved vertex fans
//! and warped source quads are intentionally outside this bounded contract.
use super::*;

type Weights = Vec<(usize, f64)>;
type Incidence = BTreeMap<[VertexId; 2], Vec<(FaceId, VertexId, VertexId)>>;

fn interpolate<const N: usize>(
    values: &[[f32; N]],
    weights: &[Weights],
) -> Result<Vec<[f32; N]>, ModelError> {
    let scale = values
        .iter()
        .flatten()
        .map(|v| f64::from(v.abs()))
        .fold(1., f64::max);
    weights
        .iter()
        .map(|w| {
            let p: [f64; N] =
                std::array::from_fn(|k| w.iter().map(|&(i, w)| f64::from(values[i][k]) * w).sum());
            let q = p.map(|v| v as f32);
            if p.iter()
                .zip(q)
                .any(|(p, q)| !q.is_finite() || (p - f64::from(q)).abs() > scale * 2e-6)
            {
                return Err(unsupported(
                    "surface_wireframe attribute interpolation exceeds channel-relative precision",
                ));
            }
            Ok(q)
        })
        .collect()
}

fn sample(
    source: &PolyMesh,
    owner: FaceId,
    points: &[[f32; 3]],
    normal: [f64; 3],
    feature: f64,
) -> Result<Vec<Weights>, ModelError> {
    let face = &source.faces[&owner];
    let triangles = face_triangles(source, face)?;
    let axis = (0..3)
        .max_by(|&a, &b| normal[a].abs().total_cmp(&normal[b].abs()))
        .unwrap();
    let project = |p: [f32; 3]| [f64::from(p[(axis + 1) % 3]), f64::from(p[(axis + 2) % 3])];
    let sub2 = |a: [f64; 2], b: [f64; 2]| [a[0] - b[0], a[1] - b[1]];
    let cross2 = |a: [f64; 2], b: [f64; 2]| a[0] * b[1] - a[1] * b[0];
    points
        .iter()
        .map(|&p| {
            let p = project(p);
            for triangle in &triangles {
                let [a, b, c] = triangle.map(|i| project(source.vertices[&face.vertices[i]]));
                let denominator = cross2(sub2(b, a), sub2(c, a));
                let edge_scale = [sub2(b,a),sub2(c,a),sub2(c,b)].into_iter().map(|d|d[0]*d[0]+d[1]*d[1]).fold(0.,f64::max);
                if denominator.abs() <= edge_scale * 1e-10 {
                    return Err(unsupported("surface_wireframe source triangle is too ill-conditioned for corner sampling"));
                }
                let u = cross2(sub2(p, a), sub2(c, a)) / denominator;
                let v = cross2(sub2(b, a), sub2(p, a)) / denominator;
                let weights = [1. - u - v, u, v];
                if weights
                    .iter()
                    .all(|w| w.is_finite() && (-1e-7..=1. + 1e-7).contains(w))
                {
                    let weights = weights.map(|w| w.clamp(0., 1.));
                    let sum = weights.iter().sum::<f64>();
                    let reconstructed: [f64;2] = std::array::from_fn(|k| (a[k]*weights[0]+b[k]*weights[1]+c[k]*weights[2])/sum);
                    if reconstructed.iter().zip(p).any(|(a,b)| (a-b).abs()>feature*2e-6) {
                        return Err(unsupported("surface_wireframe corner sample reconstruction exceeds feature-relative precision"));
                    }
                    return Ok(triangle
                        .iter()
                        .zip(weights)
                        .map(|(&i, w)| (i, w / sum))
                        .collect());
                }
            }
            Err(unsupported("surface_wireframe aperture leaves its source polygon"))
        })
        .collect()
}

fn face(
    source: &PolyMesh,
    mesh: &mut PolyMesh,
    owner: FaceId,
    vertices: Vec<VertexId>,
    weights: &[Weights],
    wall: bool,
) -> Result<FaceId, ModelError> {
    let parent = &source.faces[&owner];
    let uv = if wall {
        vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]]
    } else {
        interpolate(&parent.corner_uvs, weights)?
    };
    let id = add_face(mesh, vertices, uv.clone(), parent.material)?;
    mesh.faces.get_mut(&id).unwrap().shading = parent.shading;
    if wall {
        mesh.faces.get_mut(&id).unwrap().quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        if face_triangles(mesh, &mesh.faces[&id]).is_err() {
            mesh.faces.get_mut(&id).unwrap().quad_diagonal = Some(QuadDiagonal::OneThree);
            face_triangles(mesh, &mesh.faces[&id])?;
        }
    }
    if let Some(values) = source.game_attributes.uv1.get(&owner) {
        mesh.game_attributes.uv1.insert(
            id,
            if wall {
                uv
            } else {
                interpolate(values, weights)?
            },
        );
    }
    if let Some(values) = source.game_attributes.colors.get(&owner) {
        mesh.game_attributes
            .colors
            .insert(id, interpolate(values, weights)?);
    }
    Ok(id)
}

fn connected(seed: FaceId, wanted: &BTreeSet<FaceId>, incidence: &Incidence) -> bool {
    let mut seen = BTreeSet::from([seed]);
    let mut pending = vec![seed];
    let mut adjacent = BTreeMap::<FaceId, Vec<FaceId>>::new();
    for entries in incidence.values() {
        if entries.len() == 2 {
            adjacent.entry(entries[0].0).or_default().push(entries[1].0);
            adjacent.entry(entries[1].0).or_default().push(entries[0].0);
        }
    }
    while let Some(id) = pending.pop() {
        for &other in adjacent.get(&id).into_iter().flatten() {
            if wanted.contains(&other) && seen.insert(other) {
                pending.push(other);
            }
        }
    }
    &seen == wanted
}

pub(crate) fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    width: f32,
    thickness: f32,
) -> Result<OperationPlan, ModelError> {
    if !width.is_finite() || width <= 0. || !thickness.is_finite() || thickness <= 0. {
        return Err(invalid(
            "surface_wireframe requires positive finite width and thickness",
        ));
    }
    if faces.is_empty()
        || faces.len() > 512
        || faces.iter().collect::<BTreeSet<_>>().len() != faces.len()
    {
        return Err(invalid(
            "surface_wireframe requires 1..512 distinct selected faces",
        ));
    }
    if source.faces.len() > 4096 || source.vertices.len() > 16384 || source.edges.len() > 32768 {
        return Err(unsupported(
            "surface_wireframe source exceeds 4096 faces, 16384 vertices or 32768 edges",
        ));
    }
    let selected = select_faces(source, faces)?;
    let corners = selected
        .iter()
        .map(|id| source.faces[id].vertices.len())
        .sum::<usize>();
    if corners > 2048 {
        return Err(unsupported(
            "surface_wireframe exceeds 2048 selected corners / 8192 generated faces",
        ));
    }
    let source_triangles = source.faces.values().fold(0usize, |n, f| {
        n.saturating_add(
            f.vertices
                .len()
                .saturating_add(2 * f.hole_starts.len())
                .saturating_sub(2),
        )
    });
    if source_triangles.saturating_add(corners * 8) > 16384 {
        return Err(unsupported(
            "surface_wireframe source plus candidate exceeds 16384 triangle planning bound",
        ));
    }
    // All budgets precede expensive source/candidate geometry audits.
    boundary_extrude::source_budget(source)?;
    let vertices = selected
        .iter()
        .flat_map(|id| source.faces[id].vertices.iter().copied())
        .collect::<BTreeSet<_>>();
    if source
        .faces
        .iter()
        .any(|(id, f)| !selected.contains(id) && f.vertices.iter().any(|v| vertices.contains(v)))
    {
        return Err(unsupported(
            "surface_wireframe requires one complete surface component; unselected faces may not share its vertices",
        ));
    }
    let mut incidence = Incidence::new();
    for &id in &selected {
        let f = &source.faces[&id];
        if !f.hole_starts.is_empty()
            || f.quad_diagonal.is_some()
            || !(3..=64).contains(&f.vertices.len())
        {
            return Err(unsupported(
                "surface_wireframe requires ordinary unholed convex polygons with 3..64 corners",
            ));
        }
        for (i, j) in f.boundary_corner_pairs()? {
            let [a, b] = [f.vertices[i], f.vertices[j]];
            incidence.entry(key([a, b])).or_default().push((id, a, b));
        }
    }
    if incidence
        .values()
        .any(|v| v.len() > 2 || (v.len() == 2 && (v[0].1 != v[1].2 || v[0].2 != v[1].1)))
    {
        return Err(unsupported(
            "surface_wireframe requires oriented manifold source edges",
        ));
    }
    if !connected(*selected.first().unwrap(), &selected, &incidence) {
        return Err(unsupported(
            "surface_wireframe requires one edge-connected surface component",
        ));
    }
    // Rule out touching fans and branching boundaries before making shared roots.
    for &v in &vertices {
        let wanted = selected
            .iter()
            .filter(|id| source.faces[id].vertices.contains(&v))
            .copied()
            .collect::<BTreeSet<_>>();
        let local = incidence
            .iter()
            .filter(|(pair, _)| pair.contains(&v))
            .map(|(p, e)| (*p, e.clone()))
            .collect::<Incidence>();
        let boundary = local.values().filter(|e| e.len() == 1).count();
        if ![0, 2].contains(&boundary) || !connected(*wanted.first().unwrap(), &wanted, &local) {
            return Err(unsupported(
                "surface_wireframe source has a nonmanifold vertex fan",
            ));
        }
    }
    let mut normals = BTreeMap::new();
    let mut anchors = BTreeMap::new();
    for &owner in &selected {
        let face = &source.faces[&owner];
        let tri = face_triangles(source, face)?[0].map(|i| source.vertices[&face.vertices[i]]);
        let n = cross(sub(tri[1], tri[0]), sub(tri[2], tri[0]));
        let length = dot(n, n).sqrt();
        normals.insert(owner, n.map(|v| v / length));
        anchors.insert(owner, tri[0]);
    }
    let min_edge = incidence
        .keys()
        .map(|p| {
            let d = sub(source.vertices[&p[1]], source.vertices[&p[0]]);
            dot(d, d).sqrt()
        })
        .fold(f64::INFINITY, f64::min);
    let mut feature = min_edge
        .min(f64::from(width) * 0.5)
        .min(f64::from(thickness) * 0.5);
    // One shared direction per root, never one independent beam per edge.
    // Pick the most divergent pair; all other incident normals must coincide
    // with one of these. The sum formula avoids near-coplanar matrix inversion.
    let mut root_directions = BTreeMap::new();
    for &v in &vertices {
        let incident = selected
            .iter()
            .filter(|id| source.faces[id].vertices.contains(&v))
            .map(|id| normals[id])
            .collect::<Vec<_>>();
        let mut pair = [incident[0]; 2];
        for &a in &incident {
            for &b in &incident {
                if dot(a, b) < dot(pair[0], pair[1]) {
                    pair = [a, b];
                }
            }
        }
        let cosine = dot(pair[0], pair[1]);
        if cosine < 0. {
            return Err(unsupported(
                "surface_wireframe incident normals exceed 90 degree junction bound",
            ));
        }
        let distance = |a: [f64; 3], b: [f64; 3]| {
            dot(
                std::array::from_fn(|k| a[k] - b[k]),
                std::array::from_fn(|k| a[k] - b[k]),
            )
            .sqrt()
        };
        if incident
            .iter()
            .any(|&n| distance(n, pair[0]).min(distance(n, pair[1])) > 1e-7)
        {
            return Err(unsupported(
                "surface_wireframe requires at most two distinct incident normals per vertex",
            ));
        }
        let direction = std::array::from_fn(|k| (pair[0][k] + pair[1][k]) / (1. + cosine));
        if incident
            .iter()
            .any(|&n| (dot(n, direction) - 1.).abs() > 1e-8)
        {
            return Err(unsupported(
                "surface_wireframe junction offset-plane residual exceeds conditioning bound",
            ));
        }
        // Keep both offset layers strictly on the strut side of every aperture.
        let tangent_travel = incident
            .iter()
            .map(|&n| {
                let tangent: [f64; 3] =
                    std::array::from_fn(|k| direction[k] - dot(direction, n) * n[k]);
                f64::from(thickness) * 0.5 * dot(tangent, tangent).sqrt()
            })
            .fold(0., f64::max);
        if tangent_travel >= f64::from(width) * 0.25 {
            return Err(unsupported(
                "surface_wireframe thickness exceeds width-relative junction clearance",
            ));
        }
        root_directions.insert(v, direction);
    }
    let mut holes = BTreeMap::new();
    let mut precise_holes = BTreeMap::new();
    for &owner in &selected {
        let normal = normals[&owner];
        let ring = &source.faces[&owner].vertices;
        if ring
            .iter()
            .any(|v| dot(sub(source.vertices[v], anchors[&owner]), normal).abs() > feature * 2e-6)
        {
            return Err(unsupported(
                "surface_wireframe requires feature-relative planar source facets",
            ));
        }
        let points = ring.iter().map(|v| source.vertices[v]).collect::<Vec<_>>();
        let inward = (0..ring.len())
            .map(|i| {
                let d = sub(points[(i + 1) % ring.len()], points[i]);
                cross(normal, d.map(|v| v / dot(d, d).sqrt()))
            })
            .collect::<Vec<_>>();
        let distances = (0..ring.len())
            .map(|i| {
                f64::from(width)
                    * if incidence[&key([ring[i], ring[(i + 1) % ring.len()]])].len() == 2 {
                        0.5
                    } else {
                        1.
                    }
            })
            .collect::<Vec<_>>();
        let mut targets = vec![];
        let mut precise_targets = vec![];
        for i in 0..ring.len() {
            let prev = (i + ring.len() - 1) % ring.len();
            let a = inward[prev];
            let b = inward[i];
            let turn = dot(cross(a, b), normal);
            if turn <= 1e-8 {
                return Err(unsupported(
                    "surface_wireframe requires strictly convex source faces with conditioned corners",
                ));
            }
            let c = dot(a, b);
            let denominator = 1. - c * c;
            if denominator <= 1e-12 {
                return Err(unsupported(
                    "surface_wireframe has an ill-conditioned aperture miter",
                ));
            }
            let target: [f64; 3] = std::array::from_fn(|k| {
                f64::from(points[i][k])
                    + (a[k] * (distances[prev] - c * distances[i])
                        + b[k] * (distances[i] - c * distances[prev]))
                        / denominator
            });
            let delta: [f64; 3] = std::array::from_fn(|k| target[k] - f64::from(points[i][k]));
            if dot(delta, delta).sqrt() > f64::from(width) * 1e4 {
                return Err(unsupported(
                    "surface_wireframe aperture miter exceeds 10000 times width conditioning bound",
                ));
            }
            let q = boundary_extrude::represented(target, feature)?;
            if (dot(sub(q, points[i]), a) - distances[prev]).abs() > feature * 2e-6
                || (dot(sub(q, points[i]), b) - distances[i]).abs() > feature * 2e-6
            {
                return Err(unsupported(
                    "surface_wireframe aperture miter offset residual exceeds feature-relative precision",
                ));
            }
            // Every convex offset half-plane must contain every aperture corner.
            for j in 0..ring.len() {
                if dot(sub(q, points[j]), inward[j]) < distances[j] - feature * 4e-6 {
                    return Err(unsupported(
                        "surface_wireframe width collapses or reverses an aperture",
                    ));
                }
            }
            targets.push(q);
            precise_targets.push(target);
        }
        for i in 0..ring.len() {
            let j = (i + 1) % ring.len();
            let d = sub(targets[j], targets[i]);
            let length = dot(d, d).sqrt();
            if length <= feature * 1e-5 || dot(d, sub(points[j], points[i])) <= 0. {
                return Err(unsupported(
                    "surface_wireframe width collapses or reverses an aperture edge",
                ));
            }
            feature = feature.min(length);
        }
        holes.insert(owner, targets);
        precise_holes.insert(owner, precise_targets);
    }
    // Preserve exact f64 layer targets: aperture layers must not inherit a
    // previously rounded midpoint. Include every generated boundary edge in
    // the final global feature before converting any layer position to f32.
    let layer = |p: [f64; 3], direction: [f64; 3]| -> [[f64; 3]; 2] {
        [1., -1.].map(|sign| {
            std::array::from_fn(|k| p[k] + sign * f64::from(thickness) * 0.5 * direction[k])
        })
    };
    let root_targets = vertices
        .iter()
        .map(|&v| {
            (
                v,
                layer(source.vertices[&v].map(f64::from), root_directions[&v]),
            )
        })
        .collect::<BTreeMap<_, _>>();
    let hole_targets = precise_holes
        .iter()
        .map(|(&owner, points)| {
            (
                owner,
                points
                    .iter()
                    .map(|&p| layer(p, normals[&owner]))
                    .collect::<Vec<_>>(),
            )
        })
        .collect::<BTreeMap<_, _>>();
    let length = |a: [f64; 3], b: [f64; 3]| {
        let d: [f64; 3] = std::array::from_fn(|k| a[k] - b[k]);
        dot(d, d).sqrt()
    };
    for &owner in &selected {
        let ring = &source.faces[&owner].vertices;
        let hole = &hole_targets[&owner];
        for i in 0..ring.len() {
            let j = (i + 1) % ring.len();
            let a = root_targets[&ring[i]];
            let b = root_targets[&ring[j]];
            for side in 0..2 {
                for (p, q) in [
                    (a[side], b[side]),
                    (b[side], hole[j][side]),
                    (hole[j][side], hole[i][side]),
                    (hole[i][side], a[side]),
                ] {
                    feature = feature.min(length(p, q));
                }
            }
            feature = feature
                .min(length(a[0], a[1]))
                .min(length(hole[i][0], hole[i][1]));
        }
    }
    if !feature.is_finite() || feature <= 0. {
        return Err(unsupported(
            "surface_wireframe generated layer edges collapse",
        ));
    }
    // A later aperture can reduce the global feature. Re-audit every original
    // f64 construction target, not only its already-rounded f32 approximation.
    for (&owner, targets) in &precise_holes {
        let normal = normals[&owner];
        if source.faces[&owner]
            .vertices
            .iter()
            .any(|v| dot(sub(source.vertices[v], anchors[&owner]), normal).abs() > feature * 2e-6)
        {
            return Err(unsupported(
                "surface_wireframe source facet exceeds final feature-relative precision",
            ));
        }
        let ring = &source.faces[&owner].vertices;
        for (i, (&p, &q)) in targets.iter().zip(&holes[&owner]).enumerate() {
            if boundary_extrude::represented(p, feature)? != q {
                return Err(unsupported(
                    "surface_wireframe aperture representation changed during final precision audit",
                ));
            }
            for edge in [(i + ring.len() - 1) % ring.len(), i] {
                let j = (edge + 1) % ring.len();
                let d = sub(source.vertices[&ring[j]], source.vertices[&ring[edge]]);
                let inward = cross(normal, d.map(|v| v / dot(d, d).sqrt()));
                let distance = f64::from(width)
                    * if incidence[&key([ring[edge], ring[j]])].len() == 2 {
                        0.5
                    } else {
                        1.
                    };
                if (dot(sub(q, source.vertices[&ring[i]]), inward) - distance).abs()
                    > feature * 2e-6
                {
                    return Err(unsupported(
                        "surface_wireframe aperture offset exceeds final feature-relative precision",
                    ));
                }
            }
        }
    }
    let represented = |p| boundary_extrude::represented(p, feature);
    // Audit represented layer-plane distances after the final feature is known.
    for &owner in &selected {
        let normal = normals[&owner];
        for &v in &source.faces[&owner].vertices {
            for (side, sign) in [(0, 1.), (1, -1.)] {
                let q = represented(root_targets[&v][side])?;
                if (dot(sub(q, anchors[&owner]), normal) - sign * f64::from(thickness) * 0.5).abs()
                    > feature * 4e-6
                {
                    return Err(unsupported(
                        "surface_wireframe represented junction leaves incident offset plane",
                    ));
                }
            }
        }
        let ring = &source.faces[&owner].vertices;
        for (i, points) in hole_targets[&owner].iter().enumerate() {
            for (side, sign) in [(0, 1.), (1, -1.)] {
                let q = represented(points[side])?;
                for edge in [(i + ring.len() - 1) % ring.len(), i] {
                    let j = (edge + 1) % ring.len();
                    let a = source.vertices[&ring[edge]];
                    let d = sub(source.vertices[&ring[j]], a);
                    let inward = cross(normal, d.map(|v| v / dot(d, d).sqrt()));
                    let distance = f64::from(width)
                        * if incidence[&key([ring[edge], ring[j]])].len() == 2 {
                            0.5
                        } else {
                            1.
                        };
                    if (dot(sub(q, a), inward) - distance).abs() > feature * 4e-6 {
                        return Err(unsupported(
                            "surface_wireframe represented layer aperture leaves original inset planes",
                        ));
                    }
                }
                if (dot(sub(q, anchors[&owner]), normal) - sign * f64::from(thickness) * 0.5).abs()
                    > feature * 4e-6
                {
                    return Err(unsupported(
                        "surface_wireframe represented aperture leaves prescribed layer plane",
                    ));
                }
            }
        }
    }
    let mut mesh = source.clone();
    for id in &selected {
        mesh.faces.remove(id);
        mesh.game_attributes.uv1.remove(id);
        mesh.game_attributes.colors.remove(id);
    }
    let mut roots = BTreeMap::new();
    for &v in &vertices {
        roots.insert(
            v,
            [
                add_vertex(&mut mesh, represented(root_targets[&v][0])?)?,
                add_vertex(&mut mesh, represented(root_targets[&v][1])?)?,
            ],
        );
    }
    let mut roles = BTreeMap::<String, Vec<FaceId>>::new();
    let mut provenance = BTreeMap::new();
    let mut outer_pairs = BTreeSet::new();
    let mut aperture_pairs = BTreeSet::new();
    let mut all_front = roots.values().map(|v| v[0]).collect::<Vec<_>>();
    let mut all_back = roots.values().map(|v| v[1]).collect::<Vec<_>>();
    for (index, &owner) in selected.iter().enumerate() {
        let normal = normals[&owner];
        let ring = &source.faces[&owner].vertices;
        let points = &holes[&owner];
        let samples = sample(source, owner, points, normal, feature)?;
        let hole = hole_targets[&owner]
            .iter()
            .map(|p| {
                Ok([
                    add_vertex(&mut mesh, represented(p[0])?)?,
                    add_vertex(&mut mesh, represented(p[1])?)?,
                ])
            })
            .collect::<Result<Vec<_>, ModelError>>()?;
        all_front.extend(hole.iter().map(|v| v[0]));
        all_back.extend(hole.iter().map(|v| v[1]));
        for i in 0..ring.len() {
            let j = (i + 1) % ring.len();
            let a = roots[&ring[i]];
            let b = roots[&ring[j]];
            let weights = vec![
                vec![(i, 1.)],
                vec![(j, 1.)],
                samples[j].clone(),
                samples[i].clone(),
            ];
            for (role, side) in [("front", 0), ("back", 1)] {
                let mut vs = vec![a[side], b[side], hole[j][side], hole[i][side]];
                let mut w = weights.clone();
                if side == 1 {
                    vs.reverse();
                    w.reverse();
                }
                let id = face(source, &mut mesh, owner, vs, &w, false)?;
                roles.entry(role.into()).or_default().push(id);
                roles
                    .entry(format!("source_{index}.{role}"))
                    .or_default()
                    .push(id);
                provenance.insert(id, vec![owner]);
            }
            let weights = vec![
                samples[j].clone(),
                samples[i].clone(),
                samples[i].clone(),
                samples[j].clone(),
            ];
            let id = face(
                source,
                &mut mesh,
                owner,
                vec![hole[j][1], hole[i][1], hole[i][0], hole[j][0]],
                &weights,
                true,
            )?;
            roles.entry("aperture_walls".into()).or_default().push(id);
            roles
                .entry(format!("source_{index}.aperture_walls"))
                .or_default()
                .push(id);
            provenance.insert(id, vec![owner]);
            for pair in [[hole[i][0], hole[j][0]], [hole[i][1], hole[j][1]]] {
                aperture_pairs.insert(key(pair));
            }
            if incidence[&key([ring[i], ring[j]])].len() == 1 {
                let weights = vec![vec![(i, 1.)], vec![(j, 1.)], vec![(j, 1.)], vec![(i, 1.)]];
                let id = face(
                    source,
                    &mut mesh,
                    owner,
                    vec![a[1], b[1], b[0], a[0]],
                    &weights,
                    true,
                )?;
                roles.entry("outer_walls".into()).or_default().push(id);
                provenance.insert(id, vec![owner]);
                for side in 0..2 {
                    outer_pairs.insert(key([a[side], b[side]]));
                }
            }
        }
    }
    let walls = roles
        .get("outer_walls")
        .into_iter()
        .flatten()
        .chain(&roles["aperture_walls"])
        .copied()
        .collect::<Vec<_>>();
    roles.insert("walls".into(), walls.clone());
    roles.insert(
        "surface_wireframe".into(),
        provenance.keys().copied().collect(),
    );
    roles.entry("outer_walls".into()).or_default();
    for v in &vertices {
        mesh.vertices.remove(v);
    }
    boundary_extrude::mark_side_seams(&mut mesh, &walls)?;
    let policies = source
        .edges
        .values()
        .filter(|e| vertices.contains(&e.vertices[0]) && vertices.contains(&e.vertices[1]))
        .flat_map(|e| {
            (0..2).map(|side| (key(e.vertices.map(|v| roots[&v][side])), (e.seam, e.crease)))
        })
        .collect::<BTreeMap<_, _>>();
    for e in mesh.edges.values_mut() {
        if let Some(&(seam, crease)) = policies.get(&key(e.vertices)) {
            e.seam |= seam;
            e.crease = crease;
        }
    }
    validate(&mesh)?;
    // Audit only the new closed component; unrelated retained surfaces may be open.
    let mut solid = mesh.clone();
    solid.faces.retain(|id, _| provenance.contains_key(id));
    solid
        .game_attributes
        .uv1
        .retain(|id, _| provenance.contains_key(id));
    solid
        .game_attributes
        .colors
        .retain(|id, _| provenance.contains_key(id));
    prune(&mut solid);
    solid_orientation::certify(&solid)?;
    let mut result = detail_plan::finish(source, mesh, roles, provenance)?;
    boundary_extrude::install_edge_role(&mut result, "outer_perimeter", &outer_pairs);
    boundary_extrude::install_edge_role(&mut result, "apertures", &aperture_pairs);
    result.vertex_roles.insert("front".into(), all_front);
    result.vertex_roles.insert("back".into(), all_back);
    Ok(result)
}
