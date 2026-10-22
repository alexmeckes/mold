//! Segmented coplanar-region extrusion with an explicit local transform frame.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub offset: [f32; 3],
    /// Positive final scales along tangent and normal-cross-tangent.
    pub scale: [f32; 2],
    /// Right-handed rotation around the region's oriented normal.
    pub twist_degrees: f32,
    pub segments: u32,
    pub pivot: [f32; 3],
    /// Finite nonzero in-plane direction; normalized before use.
    pub tangent: [f32; 3],
}

fn closed(source: &PolyMesh) -> Result<bool, ModelError> {
    let mut incidence = BTreeMap::new();
    for f in source.faces.values() {
        for (i, j) in f.boundary_corner_pairs()? {
            *incidence
                .entry(key([f.vertices[i], f.vertices[j]]))
                .or_insert(0usize) += 1;
        }
    }
    Ok(incidence.values().all(|&n| n == 2))
}

pub(crate) fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    p: &Params,
) -> Result<OperationPlan, ModelError> {
    if p.offset
        .iter()
        .chain(&p.scale)
        .chain(&p.pivot)
        .chain(&p.tangent)
        .chain(std::iter::once(&p.twist_degrees))
        .any(|v| !v.is_finite())
        || p.scale.iter().any(|v| *v <= 0.)
        || !(1..=64).contains(&p.segments)
        || p.twist_degrees.abs() > 360.
        || p.twist_degrees.abs() / p.segments as f32 > 45.
    {
        return Err(invalid(
            "transformed extrusion requires finite inputs, positive scales, 1..64 segments, at most 360 degrees twist and 45 degrees per segment",
        ));
    }
    boundary_extrude::source_budget(source)?;
    let r = region::region(source, faces, true)?;
    let solid = closed(source)?;
    if solid {
        solid_orientation::certify(source)?;
    }
    let tangent = p.tangent.map(f64::from);
    let magnitude = dot(tangent, tangent).sqrt();
    if magnitude == 0. || dot(tangent, r.normal).abs() > magnitude * 1e-7 {
        return Err(invalid(
            "transformed extrusion tangent must be nonzero and lie in the region plane",
        ));
    }
    // Remove only the accepted rounding residual, so the frame is orthonormal.
    let d = dot(tangent, r.normal);
    let tangent: [f64; 3] = std::array::from_fn(|k| tangent[k] - r.normal[k] * d);
    let magnitude = dot(tangent, tangent).sqrt();
    let x = tangent.map(|v| v / magnitude);
    let y = cross(r.normal, x);
    let offset = p.offset.map(f64::from);
    let height = dot(offset, r.normal).abs();
    if height == 0. {
        return Err(invalid(
            "transformed region extrusion requires nonzero normal offset",
        ));
    }
    let vertices = r
        .faces
        .iter()
        .flat_map(|id| source.faces[id].vertices.iter().copied())
        .collect::<BTreeSet<_>>();
    let boundary_count = r.rings.iter().map(Vec::len).sum::<usize>();
    if boundary_count * p.segments as usize > 16384
        || vertices.len() + boundary_count * (p.segments as usize - 1) > 65536
    {
        return Err(unsupported(
            "transformed extrusion exceeds 16384 generated faces or 65536 vertices",
        ));
    }
    let min_edge = r
        .rings
        .iter()
        .flat_map(|ring| {
            ring.iter()
                .enumerate()
                .map(|(i, a)| (*a, ring[(i + 1) % ring.len()]))
        })
        .map(|(a, b)| {
            let d = sub(source.vertices[&b], source.vertices[&a]);
            dot(d, d).sqrt()
        })
        .fold(f64::INFINITY, f64::min);
    let scale = min_edge
        .min(height / f64::from(p.segments))
        .min(min_edge * f64::from(p.scale[0].min(p.scale[1])).min(1.));
    let boundary = r.rings.iter().flatten().copied().collect::<BTreeSet<_>>();
    let mut mesh = source.clone();
    let mut rings = vec![boundary.iter().map(|&v| (v, v)).collect::<BTreeMap<_, _>>()];
    let mut sides = vec![];
    let mut walls = vec![vec![]; r.rings.len()];
    let mut provenance = BTreeMap::new();
    for segment in 1..=p.segments {
        let t = f64::from(segment) / f64::from(p.segments);
        let theta = t * f64::from(p.twist_degrees).to_radians();
        let (sin, cos) = theta.sin_cos();
        let sx = 1. + t * (f64::from(p.scale[0]) - 1.);
        let sy = 1. + t * (f64::from(p.scale[1]) - 1.);
        let moving = if segment == p.segments {
            &vertices
        } else {
            &boundary
        };
        let mut ring = BTreeMap::new();
        for &v in moving {
            let d = sub(source.vertices[&v], p.pivot);
            let u = dot(d, x) * sx;
            let vlocal = dot(d, y) * sy;
            let w = dot(d, r.normal);
            let target = std::array::from_fn(|k| {
                f64::from(p.pivot[k])
                    + x[k] * (u * cos - vlocal * sin)
                    + y[k] * (u * sin + vlocal * cos)
                    + r.normal[k] * w
                    + t * offset[k]
            });
            let q = boundary_extrude::represented(target, scale)?;
            // The local normal displacement must survive f32 conversion.
            let displacement = dot(sub(q, source.vertices[&v]), r.normal);
            if (displacement - t * dot(offset, r.normal)).abs() > scale * 4e-6 {
                return Err(unsupported(
                    "represented extrusion ring leaves its prescribed plane",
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
