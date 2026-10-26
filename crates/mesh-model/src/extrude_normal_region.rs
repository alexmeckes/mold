//! Bounded triangle/quad-disk extrusion along a frozen source vertex-normal field.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    /// Signed distance along each selected source vertex's area-weighted normal.
    pub distance: f32,
    /// Positive uniform final scale about the selected unique-vertex centroid.
    pub taper: f32,
    pub segments: u32,
}

pub(crate) fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    p: &Params,
) -> Result<OperationPlan, ModelError> {
    if !p.distance.is_finite()
        || p.distance == 0.
        || !p.taper.is_finite()
        || p.taper <= 0.
        || !(1..=64).contains(&p.segments)
    {
        return Err(invalid(
            "normal region extrusion requires finite nonzero distance, positive taper and 1..64 segments",
        ));
    }
    boundary_extrude::source_budget(source)?;
    let selected = select_faces(source, faces)?;
    let mut normals = BTreeMap::<VertexId, [f64; 3]>::new();
    let mut average = [0.; 3];
    for &id in &selected {
        let f = &source.faces[&id];
        let mut area = [0.; 3];
        for triangle in face_triangles(source, f)? {
            let q = triangle.map(|i| source.vertices[&f.vertices[i]]);
            let n = cross(sub(q[1], q[0]), sub(q[2], q[0]));
            for k in 0..3 {
                area[k] += n[k];
            }
        }
        for k in 0..3 {
            average[k] += area[k];
        }
        // Each incident selected face contributes its entire vector area once,
        // independently of which diagonal triangulates that face.
        for &v in &f.vertices {
            let n = normals.entry(v).or_insert([0.; 3]);
            for k in 0..3 {
                n[k] += area[k];
            }
        }
    }
    let length = dot(average, average).sqrt();
    if length == 0. || !length.is_finite() {
        return Err(unsupported("normal extrusion source normals cancel"));
    }
    let direction = average.map(|x| (x / length) as f32);
    let r = curved_region_extrude::curved_region(source, faces, direction)?;
    for n in normals.values_mut() {
        let length = dot(*n, *n).sqrt();
        if length == 0. || !length.is_finite() {
            return Err(unsupported(
                "normal extrusion vertex normal is ill-conditioned",
            ));
        }
        *n = n.map(|x| x / length);
    }
    for &id in &r.faces {
        let f = &source.faces[&id];
        for triangle in face_triangles(source, f)? {
            let q = triangle.map(|i| source.vertices[&f.vertices[i]]);
            let n = cross(sub(q[1], q[0]), sub(q[2], q[0]));
            let length = dot(n, n).sqrt();
            if dot(n, r.normal) <= 0.25 * length
                || f.vertices
                    .iter()
                    .any(|v| dot(n, normals[v]) <= 0.25 * length)
            {
                return Err(unsupported(
                    "normal extrusion source fold exceeds cosine 0.25",
                ));
            }
        }
    }
    let solid = curved_region_extrude::closed(source)?;
    if solid {
        solid_orientation::certify(source)?;
    }
    let vertices = normals.keys().copied().collect::<BTreeSet<_>>();
    let boundary_count = r.rings.iter().map(Vec::len).sum::<usize>();
    if boundary_count * p.segments as usize > 16384
        || vertices.len() + boundary_count * (p.segments as usize - 1) > 65536
    {
        return Err(unsupported(
            "normal region extrusion exceeds 16384 generated faces or 65536 vertices",
        ));
    }
    let min_edge = r
        .faces
        .iter()
        .flat_map(|id| {
            let f = &source.faces[id];
            (0..f.vertices.len())
                .map(move |i| (f.vertices[i], f.vertices[(i + 1) % f.vertices.len()]))
        })
        .map(|(a, b)| {
            let d = sub(source.vertices[&b], source.vertices[&a]);
            dot(d, d).sqrt()
        })
        .fold(f64::INFINITY, f64::min);
    let scale = min_edge
        .min(f64::from(p.distance).abs() / f64::from(p.segments))
        .min(min_edge * f64::from(p.taper).min(1.));
    let mut centroid = [0.; 3];
    for &v in &vertices {
        for (k, value) in centroid.iter_mut().enumerate() {
            *value += f64::from(source.vertices[&v][k]) / vertices.len() as f64;
        }
    }
    if centroid.iter().any(|v| v.abs() > scale * 1e8)
        || f64::from(p.distance).abs() > scale * 1e8
        || vertices.iter().any(|v| {
            source.vertices[v]
                .iter()
                .any(|x| f64::from(*x).abs() > scale * 1e8)
        })
    {
        return Err(unsupported(
            "normal extrusion source/distance exceeds dimension-relative conditioning bound",
        ));
    }
    let radius = vertices
        .iter()
        .flat_map(|v| (0..3).map(move |k| (f64::from(source.vertices[v][k]) - centroid[k]).abs()))
        .fold(0., f64::max);
    if f64::from(p.taper) > scale * 1e8 / radius {
        return Err(unsupported(
            "normal extrusion taper exceeds dimension-relative conditioning bound",
        ));
    }
    let boundary = r.rings.iter().flatten().copied().collect::<BTreeSet<_>>();
    let mut mesh = source.clone();
    let mut rings = vec![boundary.iter().map(|&v| (v, v)).collect::<BTreeMap<_, _>>()];
    let mut sides = vec![];
    let mut walls = vec![vec![]; r.rings.len()];
    let mut provenance = BTreeMap::new();
    for segment in 1..=p.segments {
        let t = f64::from(segment) / f64::from(p.segments);
        let factor = 1. + t * (f64::from(p.taper) - 1.);
        let moving = if segment == p.segments {
            &vertices
        } else {
            &boundary
        };
        let mut ring = BTreeMap::new();
        for &v in moving {
            let source_point = source.vertices[&v].map(f64::from);
            let tapered: [f64; 3] =
                std::array::from_fn(|k| centroid[k] + factor * (source_point[k] - centroid[k]));
            let target =
                std::array::from_fn(|k| tapered[k] + t * f64::from(p.distance) * normals[&v][k]);
            let q = represented(target, scale)?;
            let actual = dot(
                std::array::from_fn(|k| f64::from(q[k]) - tapered[k]),
                normals[&v],
            );
            let expected = t * f64::from(p.distance);
            if actual * expected <= 0. || (actual - expected).abs() > scale * 16e-6 {
                return Err(unsupported(
                    "represented normal extrusion loses signed normal travel",
                ));
            }
            ring.insert(v, add_vertex(&mut mesh, q)?);
        }
        let previous = &rings[(segment - 1) as usize];
        for (ri, boundary_ring) in r.rings.iter().enumerate() {
            for i in 0..boundary_ring.len() {
                let a = boundary_ring[i];
                let b = boundary_ring[(i + 1) % boundary_ring.len()];
                let owner = r.owners[&key([a, b])];
                let id = boundary_extrude::side(
                    source,
                    &mut mesh,
                    owner,
                    [a, b],
                    [previous[&a], previous[&b], ring[&b], ring[&a]],
                )?;
                sides.push(id);
                walls[ri].push(id);
                provenance.insert(id, vec![owner]);
            }
        }
        rings.push(ring);
    }
    let top = rings.last().unwrap();
    for &id in &r.faces {
        mesh.faces
            .get_mut(&id)
            .unwrap()
            .vertices
            .iter_mut()
            .for_each(|v| *v = top[v]);
        provenance.insert(id, vec![id]);
    }
    for id in &r.faces {
        if mesh.faces[id].vertices.len() == 4 && mesh.faces[id].quad_diagonal.is_none() {
            mesh.faces.get_mut(id).unwrap().quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        }
        face_triangles(&mesh, &mesh.faces[id])?;
    }
    // Preserve each represented cap triangle's source-facing orientation. This
    // catches normal offsets that fold or invert a locally compressed cap.
    for &id in &r.faces {
        let old = &source.faces[&id];
        let new = &mesh.faces[&id];
        for indices in face_triangles(&mesh, new)? {
            let a = indices.map(|i| source.vertices[&old.vertices[i]]);
            let b = indices.map(|i| mesh.vertices[&new.vertices[i]]);
            let na = cross(sub(a[1], a[0]), sub(a[2], a[0]));
            let nb = cross(sub(b[1], b[0]), sub(b[2], b[0]));
            if dot(na, nb) <= 0.25 * dot(na, na).sqrt() * dot(nb, nb).sqrt() {
                return Err(unsupported(
                    "normal extrusion cap folds beyond source-facing cosine 0.25",
                ));
            }
        }
    }
    let used = mesh
        .faces
        .values()
        .flat_map(|f| f.vertices.iter().copied())
        .collect::<BTreeSet<_>>();
    for v in &vertices {
        if !used.contains(v) {
            mesh.vertices.remove(v);
        }
    }
    region::generated_edges(source, &mut mesh, &r, top, &sides)?;
    let inherited = rings
        .iter()
        .skip(1)
        .flat_map(|ring| {
            source.edges.values().filter_map(|edge| {
                Some((
                    key([*ring.get(&edge.vertices[0])?, *ring.get(&edge.vertices[1])?]),
                    edge.crease,
                ))
            })
        })
        .collect::<BTreeMap<_, _>>();
    for edge in mesh.edges.values_mut() {
        if let Some(&crease) = inherited.get(&key(edge.vertices)) {
            edge.crease = crease;
        }
    }
    // Preserve protected root-edge crease values and mapped cap policies while
    // each generated wall owns a seam chart.
    let mut roles = BTreeMap::from([
        ("cap".into(), r.faces.iter().copied().collect()),
        ("top".into(), r.faces.iter().copied().collect()),
        ("sides".into(), sides.clone()),
        ("side_faces".into(), sides),
    ]);
    roles.insert("outer_walls".into(), walls[0].clone());
    for (i, name) in r.hole_names.iter().enumerate() {
        roles.insert(format!("hole_walls.{name}"), walls[i + 1].clone());
    }
    validate(&mesh)?;

    if solid {
        solid_orientation::certify(&mesh)?;
    }
    let mut plan = detail_plan::finish(source, mesh, roles, provenance)?;
    let top_pairs = r
        .rings
        .iter()
        .flat_map(|ring| {
            ring.iter()
                .enumerate()
                .map(|(i, a)| key([top[a], top[&ring[(i + 1) % ring.len()]]]))
        })
        .collect();
    let root_pairs = r
        .rings
        .iter()
        .flat_map(|ring| {
            ring.iter()
                .enumerate()
                .map(|(i, a)| key([*a, ring[(i + 1) % ring.len()]]))
        })
        .collect();
    boundary_extrude::install_edge_role(&mut plan, "top", &top_pairs);
    boundary_extrude::install_edge_role(&mut plan, "root", &root_pairs);
    plan.vertex_roles
        .insert("top".into(), vertices.iter().map(|v| top[v]).collect());
    for (i, ring) in rings.iter().enumerate().skip(1) {
        plan.vertex_roles.insert(
            format!("ring_{i}"),
            boundary.iter().map(|v| ring[v]).collect(),
        );
    }
    Ok(plan)
}

// The smaller signed offsets supported here need a rounding budget that admits
// ordinary unit-scale f32 coordinates at a 0.01 segment spacing.
fn represented(p: [f64; 3], scale: f64) -> Result<[f32; 3], ModelError> {
    let q = p.map(|v| v as f32);
    if p.iter().zip(q).any(|(a, b)| {
        !b.is_finite() || a.abs() > scale * 1e8 || (a - f64::from(b)).abs() > scale * 8e-6
    }) {
        return Err(unsupported(
            "normal extrusion exceeds dimension-relative f32 placement bound",
        ));
    }
    Ok(q)
}
