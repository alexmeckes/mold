//! Two-quad support-row insertion with fixed boundary and solved3/5 poles.
use super::*;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    /// One endpoint of the shared source edge; chooses the template orientation.
    pub boundary_anchor: [f32; 3],
    pub anchor_tolerance: f32,
    pub max_distance: f32,
}
pub fn build(source: &PolyMesh, faces: &[FaceId], p: &Params) -> Result<OperationPlan, ModelError> {
    if faces.len() != 2
        || faces[0] == faces[1]
        || !p.anchor_tolerance.is_finite()
        || p.anchor_tolerance <= 0.
        || p.boundary_anchor.iter().any(|x| !x.is_finite())
    {
        return Err(invalid(
            "solved row insertion requires two distinct source quads and positive finite anchor tolerance",
        ));
    }
    boundary_extrude::source_budget(source)?;
    if source.edges.len() > 32768
        || !p.max_distance.is_finite()
        || p.max_distance <= 0.
        || p.max_distance > 1e6
    {
        return Err(invalid(
            "solved row requires <=32768 source edges and max_distance in(0,1e6]",
        ));
    }
    let polygons = faces
        .iter()
        .map(|id| {
            source
                .faces
                .get(id)
                .map(|f| f.vertices.clone())
                .ok_or_else(|| invalid("missing source face"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    if polygons.iter().any(|q| q.len() != 4) {
        return Err(unsupported("solved row source must contain two quads"));
    }
    let (_, internal) = quad_junction::disk(&polygons, None)?;
    if internal.len() != 1 {
        return Err(unsupported("solved row source must share exactly one edge"));
    }
    let edge = *internal.iter().next().unwrap();
    let anchors = edge
        .iter()
        .copied()
        .filter(|v| {
            let d = sub(source.vertices[v], p.boundary_anchor);
            dot(d, d).sqrt() <= f64::from(p.anchor_tolerance)
        })
        .collect::<Vec<_>>();
    if anchors.len() != 1 {
        return Err(invalid(
            "solved row anchor must uniquely identify a shared-edge endpoint",
        ));
    }
    let a = anchors[0];
    let b = *edge.iter().find(|v| **v != a).unwrap();
    let first = polygons
        .iter()
        .find(|q| (0..4).any(|i| q[i] == a && q[(i + 1) % 4] == b))
        .unwrap();
    let second = polygons
        .iter()
        .find(|q| (0..4).any(|i| q[i] == b && q[(i + 1) % 4] == a))
        .unwrap();
    let i = first.iter().position(|v| *v == a).unwrap();
    let j = second.iter().position(|v| *v == b).unwrap();
    let c = first[(i + 2) % 4];
    let d = first[(i + 3) % 4];
    let e = second[(j + 2) % 4];
    let f = second[(j + 3) % 4];
    let pos = |v| source.vertices[&v];
    // Unique uniform harmonic solution on this fixed two-interior-vertex graph.
    let u64 = std::array::from_fn(|k| {
        (3. * f64::from(pos(a)[k])
            + 3. * f64::from(pos(c)[k])
            + f64::from(pos(b)[k])
            + f64::from(pos(e)[k]))
            / 8.
    });
    let v64 = std::array::from_fn(|k| {
        (f64::from(pos(a)[k])
            + f64::from(pos(c)[k])
            + 3. * f64::from(pos(b)[k])
            + 3. * f64::from(pos(e)[k]))
            / 8.
    });
    let scale = polygons
        .iter()
        .flat_map(|q| {
            (0..4).map(move |i| {
                let delta = sub(pos(q[i]), pos(q[(i + 1) % 4]));
                dot(delta, delta).sqrt()
            })
        })
        .fold(f64::INFINITY, f64::min);
    let u = boundary_extrude::represented(u64, scale)?;
    let v = boundary_extrude::represented(v64, scale)?;
    let (mut boundary, _) = quad_junction::disk(&polygons, None)?;
    let start = boundary.iter().position(|x| *x == a).unwrap();
    boundary.rotate_left(start);
    let index = |vertex| boundary.iter().position(|x| *x == vertex).unwrap() as u32;
    let [a, b, c, d, e, f] = [a, b, c, d, e, f].map(index);
    let plan = partial_quad_strip_insert::build(
        source,
        faces,
        &partial_quad_strip_insert::Params {
            row: vec![
                pos(anchors[0]),
                u,
                v,
                pos(*edge.iter().find(|x| **x != anchors[0]).unwrap()),
            ],
            patch: quad_patch_replace::QuadPatchReplaceParams {
                boundary_anchor: p.boundary_anchor,
                anchor_tolerance: p.anchor_tolerance,
                interior_points: vec![u, v],
                topology: quad_junction::QuadJunctionTopology::Authored {
                    quads: vec![[a, 6, c, d], [6, 7, b, c], [b, 7, e, f], [7, 6, a, e]],
                },
                max_distance: p.max_distance,
                reference: None,
            },
            end_transitions: [vec![0], vec![2]],
        },
    )?;
    let mut candidate_scale = scale;
    for id in &plan.output_roles["patch"] {
        let face = &plan.topology.faces[id];
        for triangle in face_triangles(&plan.topology, face)? {
            let points = triangle.map(|i| plan.topology.vertices[&face.vertices[i]]);
            let lengths = std::array::from_fn::<_, 3, _>(|i| {
                let delta = sub(points[i], points[(i + 1) % 3]);
                dot(delta, delta).sqrt()
            });
            let normal = cross(sub(points[1], points[0]), sub(points[2], points[0]));
            let altitude = dot(normal, normal).sqrt() / lengths.iter().copied().fold(0., f64::max);
            candidate_scale = candidate_scale
                .min(altitude)
                .min(lengths.iter().copied().fold(f64::INFINITY, f64::min));
        }
    }
    boundary_extrude::represented(u64, candidate_scale)?;
    boundary_extrude::represented(v64, candidate_scale)?;
    Ok(plan)
}
