//! Matched-boundary lofts with explicit section frames and correspondence.
//! Section geometry is constructor input; resulting constants and logical face
//! recipes use the same GPU construction contract as other primitives.
use super::*;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LoftSection {
    pub profile: Profile,
    pub origin: [f32; 3],
    pub axis_u: [f32; 3],
    pub axis_v: [f32; 3],
    /// Left rotation after profile winding normalization, one entry per loop.
    /// Empty means zero for every loop, including the outer boundary.
    #[serde(default)]
    pub seam_offsets: Vec<u32>,
}
pub(crate) struct LoftOutput {
    pub roles: BTreeMap<String, Vec<FaceId>>,
    pub edge_attributes: BTreeMap<[VertexId; 2], (bool, f32)>,
}
struct Section {
    local: Vec<[f32; 2]>,
    world: Vec<[f32; 3]>,
    face: PolyFace,
    ranges: Vec<std::ops::Range<usize>>,
    normal: [f64; 3],
    triangles: usize,
}
fn prepare(section: &LoftSection) -> Result<Section, ModelError> {
    if section
        .origin
        .iter()
        .chain(&section.axis_u)
        .chain(&section.axis_v)
        .any(|x| !x.is_finite())
    {
        return Err(invalid("loft section frame must be finite"));
    }
    let u = section.axis_u.map(f64::from);
    let v = section.axis_v.map(f64::from);
    if (dot(u, u) - 1.).abs() > 1e-5 || (dot(v, v) - 1.).abs() > 1e-5 || dot(u, v).abs() > 1e-5 {
        return Err(unsupported(
            "loft section axes must be orthonormal within 1e-5",
        ));
    }
    let normal = cross(u, v);
    let length = dot(normal, normal).sqrt();
    let normal = normal.map(|x| x / length);
    let mut scratch = PolyMesh::default();
    profile::append(&mut scratch, &section.profile)?;
    let mut face = scratch.faces.values().next().unwrap().clone();
    let ranges = face.ring_ranges()?;
    if !section.seam_offsets.is_empty() && section.seam_offsets.len() != ranges.len() {
        return Err(invalid(
            "loft seam_offsets must be empty or one per outer/hole loop",
        ));
    }
    let mut local = face
        .vertices
        .iter()
        .map(|id| {
            let p = scratch.vertices[id];
            [p[0], p[1]]
        })
        .collect::<Vec<_>>();
    for (i, range) in ranges.iter().enumerate() {
        let offset = section.seam_offsets.get(i).copied().unwrap_or(0) as usize;
        if offset >= range.len() {
            return Err(invalid("loft seam offset exceeds loop corner count"));
        }
        local[range.clone()].rotate_left(offset);
    }
    face.corner_uvs = local.clone();
    let first = local[0];
    let extent = local
        .iter()
        .map(|p| {
            (f64::from(p[0]) - f64::from(first[0])).hypot(f64::from(p[1]) - f64::from(first[1]))
        })
        .fold(0., f64::max)
        .max(1e-20);
    // Keep the independent f64 target meaningful at cross-section resolution.
    if section
        .origin
        .iter()
        .chain(local.iter().flatten())
        .any(|x| f64::from(*x).abs() > extent * 1e8)
    {
        return Err(unsupported(
            "loft coordinates exceed section-relative numerical audit range 1e8",
        ));
    }
    let mut world = vec![];
    for p in &local {
        let value = std::array::from_fn::<_, 3, _>(|i| {
            (section.axis_u[i] * p[0] + section.axis_v[i] * p[1]) + section.origin[i]
        });
        for i in 0..3 {
            let expected =
                f64::from(section.origin[i]) + u[i] * f64::from(p[0]) + v[i] * f64::from(p[1]);
            if !value[i].is_finite() || (f64::from(value[i]) - expected).abs() > extent * 2e-6 {
                return Err(unsupported(
                    "loft frame evaluation exceeds section-relative error bound 2e-6",
                ));
            }
        }
        world.push(value);
    }
    let triangles = face_triangles(&scratch, scratch.faces.values().next().unwrap())?.len();
    Ok(Section {
        local,
        world,
        face,
        ranges,
        normal,
        triangles,
    })
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply(
    source: &PolyMesh,
    out: &mut PolyMesh,
    sections: &[LoftSection],
    material: u32,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<LoftOutput, ModelError> {
    if !(2..=32).contains(&sections.len()) {
        return Err(unsupported("loft requires 2..32 explicit sections"));
    }
    let prepared = sections
        .iter()
        .map(prepare)
        .collect::<Result<Vec<_>, _>>()?;
    let first = &prepared[0];
    for section in &prepared[1..] {
        if section.face.hole_names != first.face.hole_names
            || section.ranges.iter().map(|r| r.len()).collect::<Vec<_>>()
                != first.ranges.iter().map(|r| r.len()).collect::<Vec<_>>()
        {
            return Err(unsupported(
                "loft sections require matching ordered hole names and loop corner counts",
            ));
        }
    }
    let mut distances = vec![0.];
    let mut forward = None;
    for k in 0..sections.len() - 1 {
        let delta = sub(sections[k + 1].origin, sections[k].origin);
        let length = dot(delta, delta).sqrt();
        if length == 0. {
            return Err(unsupported("loft consecutive section origins must differ"));
        }
        let sign = *forward.get_or_insert(dot(delta, prepared[k].normal) > 0.);
        let direction = if sign { 1. } else { -1. };
        if [prepared[k].normal, prepared[k + 1].normal]
            .iter()
            .any(|n| direction * dot(delta, *n) <= length * 1e-6)
        {
            return Err(unsupported(
                "loft sections must progress consistently through their oriented planes",
            ));
        }
        distances.push(distances[k] + length);
    }
    let forward = forward.unwrap();
    let corners = first.local.len();
    let vertex_count = corners * sections.len();
    let side_count = corners * (sections.len() - 1);
    let face_count = side_count + 2;
    if source.vertices.len() + vertex_count > 100_000 || source.faces.len() + face_count > 100_000 {
        return Err(unsupported("loft exceeds vertex/face budget"));
    }
    let existing = source.faces.values().try_fold(0usize, |n, f| {
        Ok::<_, ModelError>(n + face_triangles(source, f)?.len())
    })?;
    if existing + 2 * side_count + first.triangles + prepared.last().unwrap().triangles
        > spatial::MAX_TRIANGLES
    {
        return Err(unsupported("loft exceeds derived triangle budget"));
    }
    source
        .next_id
        .checked_add((vertex_count + face_count + 4 * side_count + 2 * corners) as u64)
        .ok_or_else(|| invalid("loft ID capacity exhausted"))?;
    let mut mapped = vec![];
    for section in &prepared {
        let mut ring = vec![];
        for &point in &section.world {
            let id = add_vertex(out, [0.; 3])?;
            recipes.insert(
                id,
                PositionRecipe {
                    vertex: id,
                    terms: vec![],
                    matrix: IDENTITY,
                    offset: point,
                },
            );
            ring.push(id);
        }
        mapped.push(ring);
    }
    let mut roles = BTreeMap::new();
    let mut all = vec![];
    for (k, reverse, name) in [
        (0, forward, "start_cap"),
        (sections.len() - 1, !forward, "end_cap"),
    ] {
        let id = FaceId(alloc(out)?);
        let mut cap = prepared[k].face.clone();
        cap.material = material;
        cap.vertices = mapped[k].clone();
        if reverse {
            for range in &prepared[k].ranges {
                cap.vertices[range.clone()].reverse();
                cap.corner_uvs[range.clone()].reverse();
            }
        }
        out.faces.insert(id, cap);
        provenance.insert(id, vec![]);
        all.push(id);
        roles.insert(name.into(), vec![id]);
    }
    let mut outer_walls = vec![];
    let mut hole_walls = vec![];
    for (loop_index, range) in first.ranges.iter().enumerate() {
        let mut walls = vec![];
        for i in range.clone() {
            let j = if i + 1 == range.end {
                range.start
            } else {
                i + 1
            };
            let mut edge_faces = vec![];
            for k in 0..sections.len() - 1 {
                let v0 = (distances[k] / distances.last().unwrap()) as f32;
                let v1 = (distances[k + 1] / distances.last().unwrap()) as f32;
                let mut vertices = vec![
                    mapped[k][i],
                    mapped[k][j],
                    mapped[k + 1][j],
                    mapped[k + 1][i],
                ];
                let mut uvs = vec![[0., v0], [1., v0], [1., v1], [0., v1]];
                if !forward {
                    vertices.reverse();
                    uvs.reverse();
                }
                let id = add_face(out, vertices, uvs, material)?;
                out.faces.get_mut(&id).unwrap().quad_diagonal = Some(if forward {
                    QuadDiagonal::ZeroTwo
                } else {
                    QuadDiagonal::OneThree
                });
                provenance.insert(id, vec![]);
                edge_faces.push(id);
                walls.push(id);
                all.push(id);
            }
            roles.insert(format!("surfaces.edge_{i}"), edge_faces);
        }
        if loop_index == 0 {
            outer_walls = walls;
        } else {
            hole_walls.extend(&walls);
            roles.insert(
                format!("hole_walls.{}", first.face.hole_names[loop_index - 1]),
                walls,
            );
        }
    }
    let mut charts = BTreeMap::new();
    let mut edge_attributes = BTreeMap::new();
    for id in &all {
        let f = &out.faces[id];
        for (i, j) in f.boundary_corner_pairs()? {
            let pair = [f.vertices[i], f.vertices[j]];
            let uv = if pair[0] < pair[1] {
                [f.corner_uvs[i], f.corner_uvs[j]]
            } else {
                [f.corner_uvs[j], f.corner_uvs[i]]
            };
            let edge = key(pair);
            if let Some(previous) = charts.insert(edge, uv)
                && previous != uv
            {
                edge_attributes.insert(edge, (true, 0.));
            }
        }
    }
    roles.insert("faces".into(), all);
    roles.insert("outer_walls".into(), outer_walls);
    roles.insert("hole_walls".into(), hole_walls);
    Ok(LoftOutput {
        roles,
        edge_attributes,
    })
}
