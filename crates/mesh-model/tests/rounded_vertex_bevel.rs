use mesh_model::*;
use std::collections::BTreeMap;
fn cube() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn rounded(
    mesh: &PolyMesh,
    vertex: VertexId,
    width: f32,
    segments: u32,
) -> Result<OperationPlan, ModelError> {
    plan(
        mesh,
        &Operation::RoundedBevelVertices {
            vertices: vec![vertex],
            width,
            segments,
        },
    )
}
fn volume(m: &PolyMesh) -> f64 {
    m.faces
        .values()
        .flat_map(|f| {
            face_triangles(m, f)
                .unwrap()
                .into_iter()
                .map(move |t| t.map(|i| m.vertices[&f.vertices[i]].map(f64::from)))
        })
        .map(|[a, b, c]| {
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
fn closed(m: &PolyMesh) {
    validate(m).unwrap();
    let mut incidence = BTreeMap::<_, Vec<_>>::new();
    for f in m.faces.values() {
        for (a, b) in f.boundary_corner_pairs().unwrap() {
            let edge = [f.vertices[a], f.vertices[b]];
            let mut pair = edge;
            pair.sort();
            incidence.entry(pair).or_default().push(edge);
        }
    }
    assert!(
        incidence
            .values()
            .all(|es| es.len() == 2 && es[0][0] == es[1][1] && es[0][1] == es[1][0])
    );
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| a[i] * b[i]).sum()
}
fn normal(m: &PolyMesh, id: FaceId) -> [f64; 3] {
    let f = &m.faces[&id];
    let p = f
        .vertices
        .iter()
        .map(|v| m.vertices[v].map(f64::from))
        .collect::<Vec<_>>();
    let n = cross(
        std::array::from_fn(|i| p[1][i] - p[0][i]),
        std::array::from_fn(|i| p[2][i] - p[0][i]),
    );
    let l = dot(n, n).sqrt();
    n.map(|x| x / l)
}
#[test]
fn samples_quadratic_surface_with_nonplanar_curvature_and_converging_volume() {
    let m = cube();
    let v = *m.vertices.iter().find(|(_, p)| **p == [-1.; 3]).unwrap().0;
    let w = 0.4f32;
    let mut last_error = f64::INFINITY;
    // Analytic removed volume is w^3/90: integrate the positive octant
    // sqrt(x/w)+sqrt(y/w)+sqrt(z/w)<1 with x=w*a² etc.
    let exact = 8. - f64::from(w).powi(3) / 90.;
    for n in [2, 4, 8, 16] {
        let p = rounded(&m, v, w, n).unwrap();
        let out = evaluate_reference(&p).unwrap();
        closed(&out);
        assert_eq!(p.output_roles["bevel_faces"].len(), (n * n) as usize);
        assert_eq!(
            triangulate(&out).unwrap().mesh.triangles.len(),
            (12 + n * n + 3 * n) as usize
        );
        assert_eq!(
            p.vertex_roles["cut_vertices"].len(),
            ((n + 1) * (n + 2) / 2) as usize
        );
        assert_eq!(p.edge_roles["bevel_boundary"].len(), 3 * n as usize);
        assert_eq!(p.edge_roles["trimmed_edges"].len(), 3);
        for id in &p.vertex_roles["cut_vertices"] {
            let pos = out.vertices[id];
            let sum = pos
                .iter()
                .map(|x| ((f64::from(*x) + 1.) / f64::from(w)).max(0.).sqrt())
                .sum::<f64>();
            assert!((sum - 1.).abs() < 2e-5, "{pos:?}: {sum}");
        }
        let normals = p.output_roles["bevel_faces"]
            .iter()
            .map(|id| normal(&out, *id))
            .collect::<Vec<_>>();
        assert!(normals.iter().any(|n| dot(*n, normals[0]) < 0.95));
        assert!(normals.iter().all(|n| n.iter().all(|x| *x < 0.)));
        let actual = volume(&out);
        assert!(actual > 8. - f64::from(w).powi(3) / 6. && actual < exact + 1e-6);
        let error = (actual - exact).abs();
        assert!(error < last_error);
        last_error = error;
    }
    assert!(last_error < 3e-5, "{last_error}");
}
#[test]
fn sampled_boundary_joins_converge_to_analytic_source_plane_tangency() {
    let m = cube();
    let v = *m.vertices.iter().find(|(_, p)| **p == [-1.; 3]).unwrap().0;
    let mut previous = 1.;
    for n in [4, 8, 16] {
        let p = rounded(&m, v, 0.4, n).unwrap();
        let out = evaluate_reference(&p).unwrap();
        // At the middle of z=-1 boundary, the analytic derivative normal is
        // exactly [0,0,-1]. Compare adjacent sampled triangle normals.
        let mut error = 0f64;
        let mut found = false;
        for e in &p.edge_roles["bevel_boundary"] {
            let edge = &out.edges[e];
            let positions = edge.vertices.map(|v| out.vertices[&v]);
            if positions.iter().all(|p| p[2] == -1.)
                && ((positions
                    .iter()
                    .map(|p| ((p[0] + 1.) / 0.4).sqrt())
                    .sum::<f32>()
                    / 2.)
                    - 0.5)
                    .abs()
                    <= 0.51 / n as f32
            {
                for id in &p.output_roles["bevel_faces"] {
                    let f = &out.faces[id];
                    if edge.vertices.iter().all(|v| f.vertices.contains(v)) {
                        error = error.max(1. + normal(&out, *id)[2]);
                        found = true;
                    }
                }
            }
        }
        assert!(found);
        assert!(error < previous, "{n}: {error} vs {previous}");
        previous = error;
    }
    assert!(previous < 0.006, "{previous}");
}
#[test]
fn affine_trihedral_corner_support_and_disjoint_composition() {
    let base = cube();
    let v = *base
        .vertices
        .iter()
        .find(|(_, p)| **p == [-1.; 3])
        .unwrap()
        .0;
    let mut sheared = base.clone();
    for p in sheared.vertices.values_mut() {
        *p = [p[0] + 0.3 * p[1] + 0.1 * p[2], p[1] + 0.2 * p[2], p[2]];
    }
    let before = volume(&sheared);
    let p = rounded(&sheared, v, 0.3, 8).unwrap();
    let out = evaluate_reference(&p).unwrap();
    closed(&out);
    assert!(volume(&out) < before);
    let opposite = *base
        .vertices
        .iter()
        .find(|(_, p)| **p == [1.; 3])
        .unwrap()
        .0;
    let first = evaluate_reference(&rounded(&base, v, 0.3, 4).unwrap()).unwrap();
    let second = evaluate_reference(&rounded(&first, opposite, 0.3, 4).unwrap()).unwrap();
    closed(&second);
    assert!((8. - volume(&second) - 2. * (8. - volume(&first))).abs() < 1e-7);
    // An adjacent original corner can be rounded in another operation as well.
    let adjacent = *base
        .vertices
        .iter()
        .find(|(_, p)| **p == [1., -1., -1.])
        .unwrap()
        .0;
    closed(&evaluate_reference(&rounded(&first, adjacent, 0.3, 4).unwrap()).unwrap());
}
#[test]
fn retained_affine_fields_remote_entities_and_generated_chart_policies() {
    let mut m = cube();
    let v = *m.vertices.iter().find(|(_, p)| **p == [-1.; 3]).unwrap().0;
    for (&id, f) in &mut m.faces {
        f.material = id.0 as u32;
        f.shading = FaceShading::Smooth;
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| [m.vertices[v][0], m.vertices[v][1]])
            .collect();
        m.game_attributes.uv1.insert(
            id,
            f.vertices
                .iter()
                .map(|v| [m.vertices[v][1], m.vertices[v][2]])
                .collect(),
        );
        m.game_attributes.colors.insert(
            id,
            f.vertices
                .iter()
                .map(|v| {
                    let p = m.vertices[v];
                    [(p[0] + 1.) / 2., (p[1] + 1.) / 2., (p[2] + 1.) / 2., 1.]
                })
                .collect(),
        );
    }
    for (i, e) in m.edges.values_mut().enumerate() {
        e.seam = i % 2 == 0;
        e.crease = (i % 4) as f32 / 4.;
    }
    let p = rounded(&m, v, 0.4, 8).unwrap();
    let out = evaluate_reference(&p).unwrap();
    closed(&out);
    for (&id, old) in &m.faces {
        let f = &out.faces[&id];
        assert_eq!(f.material, old.material);
        assert_eq!(f.shading, old.shading);
        if !old.vertices.contains(&v) {
            assert_eq!(f, old);
            assert_eq!(out.game_attributes.uv1[&id], m.game_attributes.uv1[&id]);
        }
        for (i, vertex) in f.vertices.iter().enumerate() {
            let pos = out.vertices[vertex];
            let expected = [pos[0], pos[1]];
            assert!(
                f.corner_uvs[i]
                    .iter()
                    .zip(expected)
                    .all(|(a, b)| (*a - b).abs() < 2e-7)
            );
            assert!(
                out.game_attributes.uv1[&id][i]
                    .iter()
                    .zip([pos[1], pos[2]])
                    .all(|(a, b)| (*a - b).abs() < 2e-7)
            );
        }
    }
    for (&id, e) in &m.edges {
        if !e.vertices.contains(&v) {
            assert_eq!(out.edges[&id], *e);
        }
    }
    for (&id, pos) in &m.vertices {
        if id != v {
            assert_eq!(out.vertices[&id], *pos);
        }
    }
    for id in &p.output_roles["bevel_faces"] {
        let f = &out.faces[id];
        assert_eq!(f.shading, FaceShading::Smooth);
        assert_eq!(out.game_attributes.uv1[id], f.corner_uvs);
        for (i, v) in f.vertices.iter().enumerate() {
            let pos = out.vertices[v];
            let expected = [
                (pos[0] + 1.) / 2.,
                (pos[1] + 1.) / 2.,
                (pos[2] + 1.) / 2.,
                1.,
            ];
            assert!(
                out.game_attributes.colors[id][i]
                    .iter()
                    .zip(expected)
                    .all(|(a, b)| (*a - b).abs() < 2e-7)
            );
        }
    }
    for e in &p.edge_roles["bevel_boundary"] {
        assert!(out.edges[e].seam);
        assert_eq!(out.edges[e].crease, 0.);
    }
}
#[test]
fn rejects_unsupported_parameters_fans_precision_and_resource_bounds_atomically() {
    let m = cube();
    let v = *m.vertices.keys().next().unwrap();
    let before = m.clone();
    for (width, n) in [
        (0., 4),
        (0.5, 4),
        (0.2, 0),
        (0.2, 1),
        (0.2, 17),
        (f32::NAN, 4),
    ] {
        assert!(rounded(&m, v, width, n).is_err());
    }
    assert!(rounded(&m, VertexId(u64::MAX), 0.2, 4).is_err());
    assert!(
        plan(
            &m,
            &Operation::RoundedBevelVertices {
                vertices: vec![v, v],
                width: 0.2,
                segments: 4
            }
        )
        .is_err()
    );
    assert_eq!(m, before);
    let mut far = m.clone();
    for p in far.vertices.values_mut() {
        p[0] += 100000.;
    }
    assert!(
        rounded(&far, v, 0.1, 4)
            .unwrap_err()
            .to_string()
            .contains("f32")
    );
    let mut flat = m.clone();
    for p in flat.vertices.values_mut() {
        p[2] *= 0.00001;
    }
    assert!(rounded(&flat, v, 0.000001, 4).is_err());
    let mut partial = m.clone();
    let id = *partial
        .faces
        .iter()
        .find(|(_, f)| f.vertices.contains(&v))
        .unwrap()
        .0;
    partial
        .game_attributes
        .colors
        .insert(id, vec![[1.; 4]; partial.faces[&id].vertices.len()]);
    assert!(rounded(&partial, v, 0.2, 4).is_err());
    let mut oversized = m.clone();
    while oversized.vertices.len() <= 16384 {
        let id = VertexId(oversized.next_id);
        oversized.next_id += 1;
        oversized.vertices.insert(id, [20.; 3]);
    }
    assert!(
        rounded(&oversized, v, 0.2, 4)
            .unwrap_err()
            .to_string()
            .contains("16384 vertices")
    );
    let mut open = m.clone();
    open.faces.remove(&id);
    assert!(rounded(&open, v, 0.2, 4).is_err());
    let pyramid=obj::import_obj("v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nv 0 0 2\nf 4 3 2 1\nf 1 2 5\nf 2 3 5\nf 3 4 5\nf 4 1 5\n",&Default::default(),1).unwrap().mesh;
    let apex = *pyramid.vertices.iter().find(|(_, p)| p[2] == 2.).unwrap().0;
    assert!(rounded(&pyramid, apex, 0.2, 4).is_err());
}
#[test]
fn all_eight_corners_compose_and_ill_conditioned_fans_reject() {
    let m = cube();
    let mut out = m.clone();
    for &v in m.vertices.keys() {
        out = evaluate_reference(&rounded(&out, v, 0.25, 4).unwrap()).unwrap();
    }
    closed(&out);
    assert!(volume(&out) < 8. && volume(&out) > 7.99);
    let mut bad = m.clone();
    for p in bad.vertices.values_mut() {
        *p = [p[0] + p[1] + p[2], 0.001 * p[1], 0.001 * p[2]];
    }
    let v = *m.vertices.keys().next().unwrap();
    let error = rounded(&bad, v, 0.0001, 4).unwrap_err().to_string();
    assert!(error.contains("ill-conditioned"), "{error}");
}
#[test]
fn large_cancelling_uvs_use_f64_arithmetic_and_distant_origin_high_sampling_rejects() {
    let mut m = cube();
    let v = *m.vertices.keys().next().unwrap();
    for f in m.faces.values_mut() {
        for (i, c) in f.corner_uvs.iter_mut().enumerate() {
            *c = [
                if f.vertices[i] == v {
                    f32::MAX
                } else {
                    -f32::MAX
                },
                f32::MAX,
            ];
        }
    }
    let out = evaluate_reference(&rounded(&m, v, 0.4, 16).unwrap()).unwrap();
    closed(&out);
    assert!(
        out.faces
            .values()
            .flat_map(|f| &f.corner_uvs)
            .flatten()
            .all(|x| x.is_finite())
    );
    let mut far = cube();
    for p in far.vertices.values_mut() {
        p[0] += 1000.;
    }
    let before = far.clone();
    let error = rounded(&far, v, 0.4, 16).unwrap_err().to_string();
    assert!(error.contains("f32"), "{error}");
    assert_eq!(far, before);
}
#[test]
fn unrelated_closed_component_is_preserved_exactly() {
    let base = cube();
    let m = evaluate_reference(
        &plan(
            &base,
            &Operation::LinearArray {
                faces: base.faces.keys().copied().collect(),
                offset: [10., 0., 0.],
                count: 2,
            },
        )
        .unwrap(),
    )
    .unwrap();
    let v = *base.vertices.keys().next().unwrap();
    let out = evaluate_reference(&rounded(&m, v, 0.3, 4).unwrap()).unwrap();
    closed(&out);
    for (&id, pos) in &m.vertices {
        if !base.vertices.contains_key(&id) {
            assert_eq!(out.vertices[&id], *pos);
        }
    }
    for (&id, f) in &m.faces {
        if !base.faces.contains_key(&id) {
            assert_eq!(out.faces[&id], *f);
        }
    }
    for (&id, e) in &m.edges {
        if !base.edges.contains_key(&id) {
            assert_eq!(out.edges[&id], *e);
        }
    }
}

#[test]
fn generated_chart_blends_color_seams_and_preserves_optional_source_uv1_coverage() {
    let mut m = cube();
    let v = *m.vertices.keys().next().unwrap();
    let parents = m
        .faces
        .iter()
        .filter(|(_, f)| f.vertices.contains(&v))
        .map(|(&id, _)| id)
        .collect::<Vec<_>>();
    for (i, &id) in parents.iter().enumerate() {
        m.game_attributes.colors.insert(
            id,
            vec![[i as f32 / 2., 0.25, 0.5, 1.]; m.faces[&id].vertices.len()],
        );
    }
    m.game_attributes
        .uv1
        .insert(parents[0], m.faces[&parents[0]].corner_uvs.clone());
    let p = rounded(&m, v, 0.25, 4).unwrap();
    let out = evaluate_reference(&p).unwrap();
    closed(&out);
    for (i, &id) in parents.iter().enumerate() {
        assert!(
            out.game_attributes.colors[&id]
                .iter()
                .all(|c| *c == [i as f32 / 2., 0.25, 0.5, 1.])
        );
        assert_eq!(out.game_attributes.uv1.contains_key(&id), i == 0);
    }
    for id in &p.output_roles["bevel_faces"] {
        assert!(
            out.game_attributes.colors[id]
                .iter()
                .all(|c| *c == [0.5, 0.25, 0.5, 1.])
        );
        assert_eq!(out.game_attributes.uv1[id], out.faces[id].corner_uvs);
        assert_eq!(out.faces[id].material, m.faces[&parents[0]].material);
        assert_eq!(p.provenance[id], parents);
    }
}

#[test]
fn shallow_game_prop_box_supports_all_corner_rounding_at_both_parameter_values() {
    let m = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [4., 3., 1.] }),
        )
        .unwrap(),
    )
    .unwrap();
    for width in [0.125, 0.1875] {
        let mut out = m.clone();
        for &v in m.vertices.keys() {
            out = evaluate_reference(&rounded(&out, v, width, 4).unwrap()).unwrap();
        }
        closed(&out);
        assert!(volume(&out) < 12. && volume(&out) > 12. - 8. * f64::from(width).powi(3) / 6.);
    }
}

#[test]
fn rejects_extent_tolerated_nonplanarity_and_stored_quad_diagonals_atomically() {
    let mut stretched = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box {
                size: [1048576., 2., 2.],
            }),
        )
        .unwrap(),
    )
    .unwrap();
    for p in stretched.vertices.values_mut() {
        p[0] += 524288.;
        p[1] += 1.;
        p[2] += 1.;
    }
    let v = *stretched
        .vertices
        .iter()
        .find(|(_, p)| **p == [0., 0., 2.])
        .unwrap()
        .0;
    let far = *stretched
        .vertices
        .iter()
        .find(|(_, p)| **p == [1048576., 2., 2.])
        .unwrap()
        .0;
    // Exact planar geometry at this extent remains a supported corner.
    rounded(&stretched, v, 0.125, 4).unwrap();
    stretched.vertices.get_mut(&far).unwrap()[2] += 0.0001;
    validate(&stretched).unwrap();
    let before = stretched.clone();
    let error = rounded(&stretched, v, 0.125, 4).unwrap_err().to_string();
    assert!(error.contains("local-plane residual"), "{error}");
    assert_eq!(stretched, before);
    let mut explicit = cube();
    let v = *explicit.vertices.keys().next().unwrap();
    let id = *explicit
        .faces
        .iter()
        .find(|(_, f)| f.vertices.contains(&v))
        .unwrap()
        .0;
    for diagonal in [QuadDiagonal::ZeroTwo, QuadDiagonal::OneThree] {
        explicit.faces.get_mut(&id).unwrap().quad_diagonal = Some(diagonal);
        validate(&explicit).unwrap();
        let before = explicit.clone();
        let error = rounded(&explicit, v, 0.125, 4).unwrap_err().to_string();
        assert!(error.contains("stored quad diagonals"), "{error}");
        assert_eq!(explicit, before);
    }
}
