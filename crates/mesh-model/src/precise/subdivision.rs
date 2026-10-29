//! Bounded binary-crease Catmull-Clark pass for precise logical meshes.
//! Topology/stencils match subdivision.rs; geometry never uses a rounded mesh.
use super::*;
type Weights = BTreeMap<VertexId, f64>;
fn accumulate(out: &mut Weights, input: &Weights, scale: f64) {
    for (&v, &w) in input {
        *out.entry(v).or_default() += w * scale;
    }
}
fn point(v: VertexId) -> Weights {
    BTreeMap::from([(v, 1.)])
}
fn average(ids: &[VertexId]) -> Weights {
    let scale = 1. / ids.len() as f64;
    ids.iter().map(|&v| (v, scale)).collect()
}
fn complete_selection(
    source: &PreciseMeshV1,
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
fn smooth_weights(
    v: VertexId,
    source: &PreciseMeshV1,
    selected: &BTreeSet<FaceId>,
    vertex_edges: &BTreeMap<VertexId, Vec<[VertexId; 2]>>,
    face_weights: &BTreeMap<FaceId, Weights>,
) -> Result<Weights, ModelError> {
    let edges = &vertex_edges[&v];
    let n = edges.len();
    let incident = selected
        .iter()
        .filter(|f| source.faces[f].vertices.contains(&v))
        .collect::<Vec<_>>();
    if n < 3 || incident.len() != n {
        return Err(unsupported(
            "subdivision smooth vertex requires a complete interior fan",
        ));
    }
    let mut weights = Weights::new();
    for f in incident {
        accumulate(&mut weights, &face_weights[f], 1. / (n * n) as f64);
    }
    for pair in edges {
        accumulate(&mut weights, &average(pair), 2. / (n * n) as f64);
    }
    accumulate(&mut weights, &point(v), (n as f64 - 3.) / n as f64);
    Ok(weights)
}
fn recipe(
    source: &PreciseMeshV1,
    tolerance: f64,
    vertex: VertexId,
    weights: &Weights,
) -> Result<PrecisePositionRecipeV1, ModelError> {
    if weights.is_empty() || weights.len() > 64 {
        return Err(unsupported(
            "subdivision affine stencil exceeds 64 source vertices",
        ));
    }
    if weights.keys().any(|v| {
        source.vertices[v]
            .iter()
            .any(|x| x.abs() > tolerance * 1e13)
    }) {
        return Err(unsupported(
            "subdivision coordinate/edge scale exceeds numeric audit range 1e8",
        ));
    }
    let anchor_vertex = *weights.keys().next().unwrap();
    let anchor = source.vertices[&anchor_vertex];
    let target = std::array::from_fn(|k| {
        anchor[k]
            + weights
                .iter()
                .map(|(v, w)| w * (source.vertices[v][k] - anchor[k]))
                .sum::<f64>()
    });
    let delta = std::array::from_fn::<_, 3, _>(|k| target[k] - anchor[k]);
    let residual = delta.map(|x| x as f32);
    let offset = std::array::from_fn(|k| (delta[k] - f64::from(residual[k])) as f32);
    let result = PrecisePositionRecipeV1 {
        vertex,
        anchor_vertex,
        anchor,
        residual,
        offset,
        target,
        max_error: tolerance,
    };
    let pair = evaluate_residual_pair(&result);
    let actual = decode_residual_pair(anchor, pair);
    if pair.iter().flatten().any(|x| !x.is_finite())
        || actual.iter().any(|x| !x.is_finite())
        || (0..3).any(|k| (actual[k] - target[k]).abs() > tolerance)
    {
        return Err(unsupported(
            "subdivision stencil exceeds source-edge-relative precision error bound 1e-5",
        ));
    }
    Ok(result)
}
fn alloc(mesh: &mut PreciseMeshV1) -> Result<u64, ModelError> {
    let id = mesh.next_id;
    mesh.next_id = mesh
        .next_id
        .checked_add(1)
        .ok_or_else(|| invalid("ID space exhausted"))?;
    Ok(id)
}
fn vertex(mesh: &mut PreciseMeshV1) -> Result<VertexId, ModelError> {
    let id = VertexId(alloc(mesh)?);
    mesh.vertices.insert(id, [0.; 3]);
    Ok(id)
}
pub(super) fn rebuild_edges(
    mesh: &mut PreciseMeshV1,
    attributes: &BTreeMap<[VertexId; 2], (bool, f32)>,
) -> Result<(), ModelError> {
    let old = mesh
        .edges
        .iter()
        .map(|(&id, e)| (key(e.vertices), (id, e.clone())))
        .collect::<BTreeMap<_, _>>();
    let mut wanted = BTreeSet::new();
    for f in mesh.faces.values() {
        for (a, b) in f.boundary_corner_pairs()? {
            wanted.insert(key([f.vertices[a], f.vertices[b]]));
        }
    }
    mesh.edges.clear();
    for pair in wanted {
        let (id, mut edge) = if let Some((id, e)) = old.get(&pair) {
            (*id, e.clone())
        } else {
            (
                EdgeId(alloc(mesh)?),
                PolyEdge {
                    vertices: pair,
                    seam: false,
                    crease: 0.,
                },
            )
        };
        if let Some(&(seam, crease)) = attributes.get(&pair) {
            edge.seam = seam;
            edge.crease = crease;
        }
        mesh.edges.insert(id, edge);
    }
    Ok(())
}
fn transfer_fields(
    source: &PreciseMeshV1,
    out: &mut PreciseMeshV1,
    parent: FaceId,
    child: FaceId,
    weights: &[Vec<(usize, f32)>],
) {
    if let Some(values) = source.game_attributes.uv1.get(&parent) {
        out.game_attributes.uv1.insert(
            child,
            weights
                .iter()
                .map(|w| attribute_transfer::weighted(values, w))
                .collect(),
        );
    }
    if let Some(values) = source.game_attributes.colors.get(&parent) {
        out.game_attributes.colors.insert(
            child,
            weights
                .iter()
                .map(|w| attribute_transfer::weighted(values, w))
                .collect(),
        );
    }
}
pub(super) fn build(
    source: &PreciseMeshV1,
    faces: &[FaceId],
) -> Result<PreciseOperationPlanV1, ModelError> {
    validate(source)?;
    let (selected, vertices) = complete_selection(source, faces)?;
    let tolerance = source
        .edges
        .values()
        .filter(|e| e.vertices.iter().all(|v| vertices.contains(v)))
        .map(|e| {
            norm(sub(
                source.vertices[&e.vertices[0]],
                source.vertices[&e.vertices[1]],
            ))
        })
        .fold(f64::INFINITY, f64::min)
        * 1e-5;
    if !tolerance.is_finite() || tolerance <= 0. {
        return Err(unsupported(
            "subdivision requires nonzero finite source edge scale",
        ));
    }
    let corners = selected
        .iter()
        .map(|f| source.faces[f].vertices.len())
        .sum::<usize>();
    if source.faces.len() + corners > 100000
        || source.vertices.len() + corners + selected.len() > 100000
    {
        return Err(unsupported("subdivision exceeds mesh capacity"));
    }
    let mut mesh = source.clone();
    let mut incidence: BTreeMap<[VertexId; 2], Vec<FaceId>> = BTreeMap::new();
    let mut face_weights = BTreeMap::new();
    let mut face_points = BTreeMap::new();
    let mut recipes = BTreeMap::new();
    for &fid in &selected {
        let f = &source.faces[&fid];
        if !f.hole_starts.is_empty() {
            return Err(unsupported(
                "subdivision does not support holed faces; explicit tessellation is required",
            ));
        }
        for (a, b) in f.boundary_corner_pairs()? {
            incidence
                .entry(key([f.vertices[a], f.vertices[b]]))
                .or_default()
                .push(fid);
        }
        let weights = average(&f.vertices);
        let id = vertex(&mut mesh)?;
        recipes.insert(id, recipe(source, tolerance, id, &weights)?);
        face_weights.insert(fid, weights);
        face_points.insert(fid, id);
    }
    let lookup = source
        .edges
        .values()
        .map(|e| (key(e.vertices), e))
        .collect::<BTreeMap<_, _>>();
    let mut edge_points = BTreeMap::new();
    let mut hard_neighbors: BTreeMap<VertexId, Vec<VertexId>> = BTreeMap::new();
    let mut vertex_edges: BTreeMap<VertexId, Vec<[VertexId; 2]>> = BTreeMap::new();
    let mut attributes = BTreeMap::new();
    for (&pair, adjacent) in &incidence {
        let edge = lookup[&pair];
        if edge.crease != 0. && edge.crease != 1. {
            return Err(unsupported(
                "subdivision supports binary crease values 0 or 1 only",
            ));
        }
        let hard = adjacent.len() == 1 || edge.crease == 1.;
        for v in pair {
            vertex_edges.entry(v).or_default().push(pair);
            if hard {
                hard_neighbors.entry(v).or_default().push(if pair[0] == v {
                    pair[1]
                } else {
                    pair[0]
                });
            }
        }
        let weights = if hard {
            average(&pair)
        } else if adjacent.len() == 2 {
            let mut weights = Weights::new();
            accumulate(&mut weights, &point(pair[0]), 0.25);
            accumulate(&mut weights, &point(pair[1]), 0.25);
            for f in adjacent {
                accumulate(&mut weights, &face_weights[f], 0.25);
            }
            weights
        } else {
            return Err(unsupported("subdivision requires manifold edges"));
        };
        let id = vertex(&mut mesh)?;
        recipes.insert(id, recipe(source, tolerance, id, &weights)?);
        edge_points.insert(pair, id);
        for v in pair {
            attributes.insert(key([v, id]), (edge.seam, edge.crease));
        }
    }
    for &v in &vertices {
        let hard = hard_neighbors.get(&v).map_or(&[][..], Vec::as_slice);
        let weights = if hard.len() >= 3 {
            point(v)
        } else if hard.len() == 2 {
            let mut weights = point(v);
            for x in weights.values_mut() {
                *x *= 0.75;
            }
            for &n in hard {
                accumulate(&mut weights, &point(n), 0.125);
            }
            weights
        } else {
            smooth_weights(v, source, &selected, &vertex_edges, &face_weights)?
        };
        recipes.insert(v, recipe(source, tolerance, v, &weights)?);
    }
    // Populate the canonical child coordinates before choosing any diagonal.
    for (&v, r) in &recipes {
        mesh.vertices.insert(v, r.target);
    }
    let mut generated = vec![];
    let mut provenance = BTreeMap::new();
    for &fid in &selected {
        let f = &source.faces[&fid];
        let n = f.vertices.len();
        let center = std::array::from_fn(|k| {
            (f.corner_uvs.iter().map(|uv| f64::from(uv[k])).sum::<f64>() / n as f64) as f32
        });
        for i in 0..n {
            let previous = (i + n - 1) % n;
            let next = (i + 1) % n;
            let midpoint = |a: usize, b: usize| {
                std::array::from_fn(|k| {
                    ((f64::from(f.corner_uvs[a][k]) + f64::from(f.corner_uvs[b][k])) * 0.5) as f32
                })
            };
            let id = FaceId(alloc(&mut mesh)?);
            let mut face = f.clone();
            face.vertices = vec![
                f.vertices[i],
                edge_points[&key([f.vertices[i], f.vertices[next]])],
                face_points[&fid],
                edge_points[&key([f.vertices[previous], f.vertices[i]])],
            ];
            face.corner_uvs = vec![
                f.corner_uvs[i],
                midpoint(i, next),
                center,
                midpoint(previous, i),
            ];
            face.hole_starts.clear();
            face.hole_names.clear();
            face.quad_diagonal = Some(
                if quad::triangles(&mesh, &face, QuadDiagonal::ZeroTwo).is_ok() {
                    QuadDiagonal::ZeroTwo
                } else {
                    quad::triangles(&mesh, &face, QuadDiagonal::OneThree)?;
                    QuadDiagonal::OneThree
                },
            );
            mesh.faces.insert(id, face);
            let weights = vec![
                vec![(i, 1.)],
                vec![(i, 0.5), (next, 0.5)],
                (0..n).map(|j| (j, 1. / n as f32)).collect(),
                vec![(previous, 0.5), (i, 0.5)],
            ];
            transfer_fields(source, &mut mesh, fid, id, &weights);
            provenance.insert(id, vec![fid]);
            generated.push(id);
        }
        mesh.faces.remove(&fid);
        mesh.game_attributes.uv1.remove(&fid);
        mesh.game_attributes.colors.remove(&fid);
    }
    rebuild_edges(&mut mesh, &attributes)?;
    validate(&mesh)?;
    // Keep the original source-edge tolerance AND the shared logical precision
    // cap; the smaller limit governs every decoded configured-executor result.
    let feature = dimensional::feature(&mesh, &mesh.faces.keys().copied().collect::<Vec<_>>())?;
    let positions = recipes
        .into_values()
        .map(|mut r| {
            r.max_error = r.max_error.min(feature * 2e-6);
            r
        })
        .collect();
    let plan = PreciseOperationPlanV1 {
        authored_anchors: BTreeMap::new(),
        geometry_checks: vec![],
        audit: None,
        source: source.clone(),
        topology: mesh,
        positions,
        output_roles: BTreeMap::from([
            ("faces".into(), generated.clone()),
            ("quads".into(), generated),
        ]),
        vertex_roles: BTreeMap::new(),
        edge_roles: BTreeMap::new(),
        provenance,
    };
    validate_plan(&plan)?;
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn primitive(primitive: Primitive) -> PreciseMeshV1 {
        let legacy = crate::evaluate_reference(
            &crate::plan(&PolyMesh::default(), &Operation::Primitive(primitive)).unwrap(),
        )
        .unwrap();
        PreciseMeshV1::from(&legacy)
    }
    #[test]
    fn analytical_cube_stencils_and_closed_child_geometry() {
        let source = primitive(Primitive::Box { size: [2.; 3] });
        let faces = source.faces.keys().copied().collect::<Vec<_>>();
        let plan = build(&source, &faces).unwrap();
        let out = execute_reference(&plan).unwrap();
        assert_eq!(out.vertices.len(), 26);
        assert_eq!(out.faces.len(), 24);
        assert_eq!(out.edges.len(), 48);
        for (&v, p) in &source.vertices {
            for (k, &coordinate) in p.iter().enumerate() {
                assert!((out.vertices[&v][k] - coordinate * (5. / 9.)).abs() < 1e-14);
            }
        }
        assert_eq!(plan.output_roles["quads"].len(), 24);
        validate(&out).unwrap();
        let decoded =
            serde_json::from_str::<PreciseOperationPlanV1>(&serde_json::to_string(&plan).unwrap())
                .unwrap();
        assert_eq!(decoded, plan);
    }
    #[test]
    fn plane_boundary_stencils_and_nondefault_corner_fields_and_masks() {
        let mut source = primitive(Primitive::Plane { size: [2.; 2] });
        let parent = *source.faces.keys().next().unwrap();
        let face = source.faces.get_mut(&parent).unwrap();
        face.material = 17;
        face.shading = FaceShading::Smooth;
        let uv = face.corner_uvs.clone();
        source
            .game_attributes
            .uv1
            .insert(parent, uv.iter().map(|p| [p[0] + 2., p[1] + 3.]).collect());
        source
            .game_attributes
            .colors
            .insert(parent, uv.iter().map(|p| [p[0], p[1], 0.25, 1.]).collect());
        let edge = source.edges.values_mut().next().unwrap();
        edge.seam = true;
        edge.crease = 1.;
        let plan = build(&source, &[parent]).unwrap();
        let out = execute_reference(&plan).unwrap();
        assert_eq!(out.vertices.len(), 9);
        assert_eq!(out.faces.len(), 4);
        for (&v, p) in &source.vertices {
            for (k, &coordinate) in p.iter().enumerate() {
                assert_eq!(out.vertices[&v][k], coordinate * 0.75);
            }
        }
        for (id, face) in &out.faces {
            assert_eq!(face.material, 17);
            assert_eq!(face.shading, FaceShading::Smooth);
            for (i, p) in face.corner_uvs.iter().enumerate() {
                assert_eq!(out.game_attributes.uv1[id][i], [p[0] + 2., p[1] + 3.]);
                assert_eq!(out.game_attributes.colors[id][i], [p[0], p[1], 0.25, 1.]);
            }
        }
        assert_eq!(
            out.edges
                .values()
                .filter(|e| e.seam && e.crease == 1.)
                .count(),
            2
        );
        assert!(out.faces.keys().all(|f| plan.provenance[f] == vec![parent]));
    }
    #[test]
    fn partial_components_and_fractional_creases_reject() {
        let mut source = primitive(Primitive::Box { size: [2.; 3] });
        let faces = source.faces.keys().copied().collect::<Vec<_>>();
        assert!(
            build(&source, &faces[..1])
                .unwrap_err()
                .to_string()
                .contains("complete vertex-connected components")
        );
        source.edges.values_mut().next().unwrap().crease = 0.5;
        assert!(
            build(&source, &faces)
                .unwrap_err()
                .to_string()
                .contains("binary crease values")
        );
    }
    #[test]
    fn stencil_source_count_and_coordinate_conditioning_remain_bounded() {
        let mut source = primitive(Primitive::Box { size: [2.; 3] });
        let weights = (1..=65)
            .map(|i| (VertexId(i), 1. / 65.))
            .collect::<Weights>();
        assert!(
            recipe(&source, 1., VertexId(999), &weights)
                .unwrap_err()
                .to_string()
                .contains("64 source vertices")
        );
        for p in source.vertices.values_mut() {
            p[0] += 1e10;
        }
        let faces = source.faces.keys().copied().collect::<Vec<_>>();
        assert!(
            build(&source, &faces)
                .unwrap_err()
                .to_string()
                .contains("numeric audit range 1e8")
        );
    }
}
