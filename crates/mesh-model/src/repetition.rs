//! Explicit disjoint component copies. No implicit seam welding or joining.
use super::*;
pub(crate) type Transform = ([[f64; 3]; 3], [f64; 3], bool);
pub(crate) struct RepeatOutput {
    pub roles: BTreeMap<String, Vec<FaceId>>,
    pub edge_attributes: BTreeMap<[VertexId; 2], (bool, f32)>,
}
pub(crate) fn complete_selection(
    source: &PolyMesh,
    faces: &[FaceId],
) -> Result<(BTreeSet<FaceId>, BTreeSet<VertexId>), ModelError> {
    let selected = faces.iter().copied().collect::<BTreeSet<_>>();
    if selected.is_empty()
        || selected.len() != faces.len()
        || selected.iter().any(|id| !source.faces.contains_key(id))
    {
        return Err(invalid(
            "operation requires unique existing faces of complete components",
        ));
    }
    let vertices = selected
        .iter()
        .flat_map(|f| source.faces[f].vertices.iter().copied())
        .collect::<BTreeSet<_>>();
    if source
        .faces
        .iter()
        .any(|(id, f)| !selected.contains(id) && f.vertices.iter().any(|v| vertices.contains(v)))
    {
        return Err(unsupported(
            "operation selection must contain complete vertex-connected components",
        ));
    }
    Ok((selected, vertices))
}
fn axis(v: [f32; 3]) -> Result<[f64; 3], ModelError> {
    if v.iter().any(|x| !x.is_finite()) {
        return Err(invalid("axis must be finite"));
    }
    let v = v.map(f64::from);
    let length = dot(v, v).sqrt();
    if length == 0. {
        return Err(invalid("axis must be nonzero"));
    }
    Ok(v.map(|x| x / length))
}
fn finite(v: [f32; 3]) -> Result<(), ModelError> {
    if v.iter().any(|x| !x.is_finite()) {
        Err(invalid("transform coordinates must be finite"))
    } else {
        Ok(())
    }
}
fn count(n: u32) -> Result<(), ModelError> {
    if !(1..=16).contains(&n) {
        Err(unsupported(
            "array count includes original and must be in 1..16",
        ))
    } else {
        Ok(())
    }
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn copies(
    source: &PolyMesh,
    out: &mut PolyMesh,
    faces: &[FaceId],
    transforms: Vec<Transform>,
    keep: bool,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<RepeatOutput, ModelError> {
    let (selected, vertices) = complete_selection(source, faces)?;
    if source.vertices.len() + vertices.len() * transforms.len() > 100000
        || source.faces.len() + selected.len() * transforms.len() > 100000
    {
        return Err(unsupported("repetition exceeds mesh capacity"));
    }
    let tolerance = source
        .edges
        .values()
        .filter(|e| e.vertices.iter().all(|v| vertices.contains(v)))
        .map(|e| {
            let d = sub(
                source.vertices[&e.vertices[0]],
                source.vertices[&e.vertices[1]],
            );
            dot(d, d).sqrt()
        })
        .fold(f64::INFINITY, f64::min)
        * 1e-5;
    let mut roles = BTreeMap::new();
    let mut all = if keep {
        selected.iter().copied().collect::<Vec<_>>()
    } else {
        vec![]
    };
    let mut created = vec![];
    let mut attributes = BTreeMap::new();
    for (i, (precise_matrix, precise_offset, reverse)) in transforms.into_iter().enumerate() {
        if vertices.iter().any(|v| {
            source.vertices[v]
                .iter()
                .any(|x| f64::from(*x).abs() > tolerance * 1e13)
        }) || precise_offset.iter().any(|x| x.abs() > tolerance * 1e13)
        {
            return Err(unsupported(
                "repetition coordinate/edge scale exceeds numeric audit range 1e8",
            ));
        }
        let matrix = precise_matrix.map(|row| row.map(|x| x as f32));
        let offset = precise_offset.map(|x| x as f32);
        for &v in &vertices {
            let p = source.vertices[&v];
            for k in 0..3 {
                let expected = dot(precise_matrix[k], p.map(f64::from)) + precise_offset[k];
                let xy = matrix[k][0] * p[0] + matrix[k][1] * p[1];
                let actual = (xy + matrix[k][2] * p[2]) + offset[k];
                if !actual.is_finite() || (f64::from(actual) - expected).abs() > tolerance {
                    return Err(unsupported(
                        "repetition transform exceeds source-edge-relative f32 error bound 1e-5",
                    ));
                }
            }
        }
        let mut mapping = BTreeMap::new();
        for &v in &vertices {
            let id = add_vertex(out, [0.; 3])?;
            mapping.insert(v, id);
            recipes.insert(
                id,
                PositionRecipe {
                    vertex: id,
                    terms: vec![PositionTerm {
                        source: v,
                        weight: 1.,
                    }],
                    matrix,
                    offset,
                },
            );
        }
        let mut instance = vec![];
        for &fid in &selected {
            let source_face = &source.faces[&fid];
            let mut face = source_face.clone();
            face.vertices = face.vertices.iter().map(|v| mapping[v]).collect();
            if reverse {
                for range in face.ring_ranges()? {
                    face.vertices[range.start + 1..range.end].reverse();
                    face.corner_uvs[range.start + 1..range.end].reverse();
                }
            }
            let id = FaceId(alloc(out)?);
            out.faces.insert(id, face);
            if let Some(values) = source.game_attributes.uv1.get(&fid) {
                let mut values = values.clone();
                if reverse {
                    for range in source_face.ring_ranges()? {
                        values[range.start + 1..range.end].reverse();
                    }
                }
                out.game_attributes.uv1.insert(id, values);
            }
            if let Some(values) = source.game_attributes.colors.get(&fid) {
                let mut values = values.clone();
                if reverse {
                    for range in source_face.ring_ranges()? {
                        values[range.start + 1..range.end].reverse();
                    }
                }
                out.game_attributes.colors.insert(id, values);
            }
            provenance.insert(id, vec![fid]);
            instance.push(id);
            created.push(id);
            all.push(id);
        }
        for e in source.edges.values() {
            if e.vertices.iter().all(|v| vertices.contains(v)) {
                attributes.insert(key(e.vertices.map(|v| mapping[&v])), (e.seam, e.crease));
            }
        }
        roles.insert(format!("instance_{}", i + 1), instance);
    }
    if !keep {
        for id in selected {
            out.faces.remove(&id);
            out.game_attributes.uv1.remove(&id);
            out.game_attributes.colors.remove(&id);
        }
        for v in vertices {
            out.vertices.remove(&v);
        }
    }
    roles.insert("faces".into(), all);
    roles.insert("copies".into(), created);
    Ok(RepeatOutput {
        roles,
        edge_attributes: attributes,
    })
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn mirror(
    source: &PolyMesh,
    out: &mut PolyMesh,
    faces: &[FaceId],
    origin: [f32; 3],
    normal: [f32; 3],
    keep_original: bool,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<RepeatOutput, ModelError> {
    finite(origin)?;
    let n = axis(normal)?;
    let m = std::array::from_fn(|i| {
        std::array::from_fn(|j| (if i == j { 1. } else { 0. }) - 2. * n[i] * n[j])
    });
    let d = 2. * dot(origin.map(f64::from), n);
    let offset = n.map(|x| d * x);
    copies(
        source,
        out,
        faces,
        vec![(m, offset, true)],
        keep_original,
        recipes,
        provenance,
    )
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn linear_array(
    source: &PolyMesh,
    out: &mut PolyMesh,
    faces: &[FaceId],
    offset: [f32; 3],
    n: u32,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<RepeatOutput, ModelError> {
    count(n)?;
    finite(offset)?;
    let transforms = (1..n)
        .map(|i| {
            (
                IDENTITY.map(|row| row.map(f64::from)),
                offset.map(|x| f64::from(x) * f64::from(i)),
                false,
            )
        })
        .collect();
    copies(source, out, faces, transforms, true, recipes, provenance)
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn radial_array(
    source: &PolyMesh,
    out: &mut PolyMesh,
    faces: &[FaceId],
    origin: [f32; 3],
    direction: [f32; 3],
    step_degrees: f32,
    n: u32,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<RepeatOutput, ModelError> {
    count(n)?;
    finite(origin)?;
    let a = axis(direction)?;
    if !step_degrees.is_finite() || step_degrees.abs() > 3600. {
        return Err(invalid(
            "radial array step must be finite within 3600 degrees",
        ));
    }
    let mut transforms = vec![];
    for i in 1..n {
        let theta = (f64::from(step_degrees) * f64::from(i)).to_radians();
        let (c, s) = (theta.cos(), theta.sin());
        let skew = [[0., -a[2], a[1]], [a[2], 0., -a[0]], [-a[1], a[0], 0.]];
        let m64: [[f64; 3]; 3] = std::array::from_fn(|j| {
            std::array::from_fn(|k| {
                c * (if j == k { 1. } else { 0. }) + (1. - c) * a[j] * a[k] + s * skew[j][k]
            })
        });
        let o = origin.map(f64::from);
        let offset = std::array::from_fn(|j| o[j] - dot(m64[j], o));
        transforms.push((m64, offset, false));
    }
    copies(source, out, faces, transforms, true, recipes, provenance)
}
