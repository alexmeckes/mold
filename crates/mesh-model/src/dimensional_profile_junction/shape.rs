use super::*;

pub(super) struct Stage {
    pub mesh: PolyMesh,
    pub controls: BTreeSet<VertexId>,
    pub center: VertexId,
    pub radial: VertexId,
}

pub(super) struct IdealGuides {
    pub targets: BTreeMap<VertexId, [f64; 3]>,
    pub controls: BTreeSet<VertexId>,
    pub center: VertexId,
    pub radial: VertexId,
}

struct Layout {
    ids: Vec<VertexId>,
    controls: BTreeSet<VertexId>,
    center: VertexId,
    radial: VertexId,
    sections: Vec<Vec<VertexId>>,
    normal: [f64; 3],
}

fn layout(source: &PolyMesh, faces: &[FaceId], params: &Params) -> Result<Layout, ModelError> {
    boundary_extrude::source_budget(source)?;
    let selected = select_faces(source, faces)?;
    if selected.len() != faces.len() {
        return Err(invalid(
            "dimensional junction source faces must be distinct",
        ));
    }
    let original = selected
        .iter()
        .map(|id| {
            let face = &source.faces[id];
            if face.vertices.len() != 4 || !face.hole_starts.is_empty() {
                return Err(unsupported(
                    "dimensional junction source must contain quads without holes",
                ));
            }
            Ok(face.vertices.clone())
        })
        .collect::<Result<Vec<_>, ModelError>>()?;
    let (mut boundary, _) = quad_junction::disk(&original, None)?;
    let anchored = |ids: &[VertexId], anchor: [f64; 3]| -> Result<VertexId, ModelError> {
        let matches = ids
            .iter()
            .copied()
            .filter(|v| {
                let d = std::array::from_fn(|k| f64::from(source.vertices[v][k]) - anchor[k]);
                dot(d, d) <= params.anchor_tolerance.powi(2)
            })
            .collect::<Vec<_>>();
        if matches.len() != 1 {
            return Err(invalid(
                "dimensional junction anchor must match exactly one source vertex",
            ));
        }
        Ok(matches[0])
    };
    let start = anchored(&boundary, params.boundary_anchor)?;
    let index = boundary.iter().position(|v| *v == start).unwrap();
    boundary.rotate_left(index);
    let fixed = boundary.iter().copied().collect::<BTreeSet<_>>();
    let controls = original
        .iter()
        .flatten()
        .copied()
        .filter(|v| !fixed.contains(v))
        .collect::<BTreeSet<_>>();
    if source
        .faces
        .iter()
        .any(|(id, f)| !selected.contains(id) && f.vertices.iter().any(|v| controls.contains(v)))
    {
        return Err(unsupported(
            "dimensional junction selected interior vertices require complete source face fans",
        ));
    }
    let ids = controls.iter().copied().collect::<Vec<_>>();
    let center = anchored(&ids, params.center_anchor)?;
    let radial = anchored(&ids, params.radial_anchor)?;
    let mut normal = [0.; 3];
    let origin = source.vertices[&center].map(f64::from);
    for q in original.iter().filter(|q| q.contains(&center)) {
        for i in 0..4 {
            let a = std::array::from_fn(|k| f64::from(source.vertices[&q[i]][k]) - origin[k]);
            let b =
                std::array::from_fn(|k| f64::from(source.vertices[&q[(i + 1) % 4]][k]) - origin[k]);
            let n = cross(a, b);
            for k in 0..3 {
                normal[k] += n[k];
            }
        }
    }
    let length = dot(normal, normal).sqrt();
    if !length.is_finite() || length <= 0. {
        return Err(unsupported(
            "dimensional junction needs a resolved source area frame",
        ));
    }
    normal = normal.map(|x| x / length);
    let mut sections = vec![];
    let mut claimed = BTreeSet::new();
    for incoming in &params.incoming {
        let start = incoming.boundary_start as usize;
        let count = incoming.boundary_count as usize;
        if start >= boundary.len() || count < 5 || count > boundary.len() {
            return Err(invalid(
                "dimensional junction incoming sections need at least five boundary vertices",
            ));
        }
        let section = (0..count)
            .map(|i| boundary[(start + i) % boundary.len()])
            .collect::<Vec<_>>();
        if section.iter().any(|v| !claimed.insert(*v)) {
            return Err(invalid(
                "dimensional junction incoming sections must be disjoint",
            ));
        }
        sections.push(section);
    }
    Ok(Layout {
        ids,
        controls,
        center,
        radial,
        sections,
        normal,
    })
}

pub(super) fn ideal_guides(
    source: &PolyMesh,
    faces: &[FaceId],
    params: &Params,
) -> Result<IdealGuides, ModelError> {
    let Layout {
        ids,
        controls,
        center,
        radial,
        sections,
        normal,
    } = layout(source, faces, params)?;
    let mut points = ids
        .iter()
        .map(|v| source.vertices[v].map(f64::from))
        .collect::<Vec<_>>();
    if params.background_mapping == BackgroundMapping::NormalOffset {
        super::normal_sections::dimension_guides(
            source,
            faces,
            &ids,
            &sections,
            params,
            normal,
            &mut points,
            center,
        )?;
    } else {
        dimension_guides(source, &sections, params, normal, &mut points, center)?;
    }
    let targets = ids.iter().copied().zip(points).collect::<BTreeMap<_, _>>();
    Ok(IdealGuides {
        targets,
        controls,
        center,
        radial,
    })
}

#[cfg(test)]
pub(super) fn inspect_normal_mouths(
    source: &PolyMesh,
    faces: &[FaceId],
    params: &Params,
) -> Result<serde_json::Value, ModelError> {
    let Layout {
        center,
        sections,
        normal,
        ..
    } = layout(source, faces, params)?;
    super::normal_sections::inspect_mouths(source, &sections, params, normal, center)
}

pub(super) fn prepare(
    source: &PolyMesh,
    faces: &[FaceId],
    params: &Params,
) -> Result<Stage, ModelError> {
    let IdealGuides {
        targets,
        controls,
        center,
        radial,
    } = ideal_guides(source, faces, params)?;
    let mut mesh = source.clone();
    let scale = quad_support_rows::feature_scale(source, faces)?;
    for (&v, &target) in &targets {
        let delta = std::array::from_fn(|k| target[k] - f64::from(source.vertices[&v][k]));
        if dot(delta, delta).sqrt() > params.max_motion {
            return Err(unsupported(
                "dimensional full-profile guide exceeds max_motion",
            ));
        }
        let p = boundary_extrude::represented(target, scale)
            .map_err(|e| context(e, "coarse profile target representation"))?;
        let delta = std::array::from_fn(|k| f64::from(p[k]) - f64::from(source.vertices[&v][k]));
        if dot(delta, delta).sqrt() > params.max_motion {
            return Err(unsupported(
                "dimensional represented full-profile guide exceeds max_motion",
            ));
        }
        mesh.vertices.insert(v, p);
    }
    boundary_resample::audit(&mesh, &targets, faces)
        .map_err(|e| context(e, "coarse full-profile precision audit"))?;
    for id in faces {
        let face = &mesh.faces[id];
        quad_edit::eligible_quad(&mesh, face, true)?;
        for triangle in face_triangles(source, &source.faces[id])? {
            let old = triangle.map(|i| source.vertices[&face.vertices[i]].map(f64::from));
            let ideal = triangle.map(|i| {
                targets
                    .get(&face.vertices[i])
                    .copied()
                    .unwrap_or(source.vertices[&face.vertices[i]].map(f64::from))
            });
            let represented = triangle.map(|i| mesh.vertices[&face.vertices[i]].map(f64::from));
            let sub = |a: [f64; 3], b: [f64; 3]| std::array::from_fn(|k| a[k] - b[k]);
            let normal = cross(sub(old[1], old[0]), sub(old[2], old[0]));
            for next in [ideal, represented] {
                if dot(normal, cross(sub(next[1], next[0]), sub(next[2], next[0]))) <= 0. {
                    return Err(unsupported(
                        "dimensional coarse profile shape would invert a triangle",
                    ));
                }
            }
        }
    }
    validate(&mesh).map_err(|e| context(e, "coarse full-profile contact audit"))?;
    quad_patch_replace::audit_distance(source, faces, &mesh, faces, floor(params.max_distance)?)
        .map_err(|e| context(e, "coarse full-profile distance audit"))?;
    Ok(Stage {
        mesh,
        controls,
        center,
        radial,
    })
}
