//! Bounded rigid placement of complete vertex-connected components.
use super::*;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub matrix: [[f64; 3]; 3],
    pub offset: [f64; 3],
}
pub fn build(
    source: &PreciseMeshV1,
    faces: &[FaceId],
    params: &Params,
) -> Result<PreciseOperationPlanV1, ModelError> {
    validate(source)?;
    if faces.is_empty()
        || faces.len() > 100000
        || faces.iter().copied().collect::<BTreeSet<_>>().len() != faces.len()
    {
        return Err(invalid(
            "precise placement requires 1..=100000 unique faces",
        ));
    }
    if params
        .matrix
        .iter()
        .flatten()
        .chain(params.offset.iter())
        .any(|x| !x.is_finite())
    {
        return Err(invalid("precise placement requires finite operands"));
    }
    for i in 0..3 {
        for j in 0..3 {
            if (dot(params.matrix[i], params.matrix[j]) - if i == j { 1. } else { 0. }).abs()
                > 1e-12
            {
                return Err(unsupported(
                    "precise placement requires an orthonormal rigid matrix",
                ));
            }
        }
    }
    if (dot(params.matrix[0], cross(params.matrix[1], params.matrix[2])) - 1.).abs() > 1e-12 {
        return Err(unsupported("precise placement requires a proper rotation"));
    }
    let selected = faces.iter().copied().collect::<BTreeSet<_>>();
    let mut vertices = BTreeSet::new();
    for f in faces {
        vertices.extend(
            source
                .faces
                .get(f)
                .ok_or_else(|| invalid("missing placement face"))?
                .vertices
                .iter()
                .copied(),
        );
    }
    if source
        .faces
        .iter()
        .any(|(id, f)| !selected.contains(id) && f.vertices.iter().any(|v| vertices.contains(v)))
    {
        return Err(unsupported(
            "precise placement requires complete vertex-connected components",
        ));
    }
    let mut topology = source.clone();
    let source_scale = super::dimensional::feature(source, faces)?;
    if vertices.iter().any(|v| {
        source.vertices[v]
            .iter()
            .any(|x| x.abs() > source_scale * 1e8)
    }) || params.offset.iter().any(|x| x.abs() > source_scale * 1e8)
    {
        return Err(unsupported(
            "precise placement source/offset range exceeds 1e8 times source feature",
        ));
    }
    let scale = source_scale;
    let mut positions = Vec::new();
    for &vertex in &vertices {
        let anchor = source.vertices[&vertex];
        let target = std::array::from_fn(|k| dot(params.matrix[k], anchor) + params.offset[k]);
        let delta = sub(target, anchor);
        let residual = delta.map(|x| x as f32);
        let offset = std::array::from_fn(|k| (delta[k] - f64::from(residual[k])) as f32);
        positions.push(PrecisePositionRecipeV1 {
            vertex,
            anchor_vertex: vertex,
            anchor,
            residual,
            offset,
            target,
            max_error: scale * 2e-6,
        });
        topology.vertices.insert(vertex, target);
    }
    let final_scale = super::dimensional::feature(
        &topology,
        &topology.faces.keys().copied().collect::<Vec<_>>(),
    )?;
    let scale = source_scale.min(final_scale);
    if positions
        .iter()
        .any(|r| r.target.iter().any(|x| x.abs() > scale * 1e8))
    {
        return Err(unsupported(
            "precise placement target range exceeds 1e8 times feature",
        ));
    }
    for recipe in &mut positions {
        recipe.max_error = scale * 2e-6;
    }
    let plan = PreciseOperationPlanV1 {
        authored_anchors: BTreeMap::new(),
        source: source.clone(),
        topology,
        positions,
        geometry_checks: vec![],
        audit: None,
        output_roles: BTreeMap::from([("faces".into(), faces.to_vec())]),
        vertex_roles: BTreeMap::from([("vertices".into(), vertices.iter().copied().collect())]),
        edge_roles: BTreeMap::new(),
        provenance: faces.iter().map(|&f| (f, vec![f])).collect(),
    };
    validate_plan(&plan)?;
    execute_reference(&plan)?;
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn source() -> PreciseMeshV1 {
        PreciseMeshV1::from(
            &crate::evaluate_reference(
                &crate::plan(
                    &PolyMesh::default(),
                    &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
                )
                .unwrap(),
            )
            .unwrap(),
        )
    }
    #[test]
    fn unrelated_small_component_keeps_global_guard_and_exact_identity() {
        let mut mesh = source();
        let selected = mesh.faces.keys().copied().collect::<Vec<_>>();
        let second = source();
        let base = mesh.next_id;
        for (id, p) in second.vertices {
            mesh.vertices.insert(
                VertexId(id.0 + base),
                [p[0] * 0.01 + 5., p[1] * 0.01, p[2] * 0.01],
            );
        }
        for (id, mut f) in second.faces {
            for v in &mut f.vertices {
                v.0 += base;
            }
            mesh.faces.insert(FaceId(id.0 + base), f);
        }
        for (id, mut e) in second.edges {
            for v in &mut e.vertices {
                v.0 += base;
            }
            mesh.edges.insert(EdgeId(id.0 + base), e);
        }
        mesh.next_id = base + second.next_id;
        let p = Params {
            matrix: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            offset: [0.; 3],
        };
        assert_eq!(
            execute_reference(&build(&mesh, &selected, &p).unwrap()).unwrap(),
            mesh
        );
        let mut huge = p.clone();
        huge.offset[0] = 1e10;
        assert!(build(&mesh, &selected, &huge).is_err());
        let mut far = mesh.clone();
        for p in far.vertices.values_mut() {
            p[0] += 1e10;
        }
        huge.offset[0] = -1e10;
        assert!(build(&far, &selected, &huge).is_err());
    }
    #[test]
    fn rigid_guards_and_immutable_compensation() {
        let s = source();
        let f = s.faces.keys().copied().collect::<Vec<_>>();
        let mut p = Params {
            matrix: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            offset: [16.123456789, 0., 0.],
        };
        let plan = build(&s, &f, &p).unwrap();
        let output = execute_reference(&plan).unwrap();
        for r in &plan.positions {
            assert_eq!(r.anchor, s.vertices[&r.vertex]);
            assert!((output.vertices[&r.vertex][0] - r.target[0]).abs() < 1e-12);
        }
        assert!(build(&s, &f[..1], &p).is_err());
        p.matrix[0][0] = 2.;
        assert!(build(&s, &f, &p).is_err());
        p.matrix[0][0] = -1.;
        assert!(build(&s, &f, &p).is_err());
        p.matrix[0][0] = 1.;
        p.offset[0] = 1e20 + 123.;
        assert!(build(&s, &f, &p).is_err());
    }
}
