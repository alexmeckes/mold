use mesh_model::{quad_strip_remove::Params, *};

fn fixture(height: f32, extra_row: bool) -> (PolyMesh, Vec<EdgeId>, Vec<VertexId>) {
    let rows = if extra_row { 4 } else { 3 };
    let mut text = String::new();
    for r in 1..=rows {
        for [x, y] in [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]] {
            text.push_str(&format!("v {} {} 0\n", x * r as f32, y * r as f32));
        }
    }
    for row in 0..rows - 1 {
        for i in 0..4 {
            let j = (i + 1) % 4;
            text.push_str(&format!(
                "f {} {} {} {}\n",
                row * 4 + i + 1,
                (row + 1) * 4 + i + 1,
                (row + 1) * 4 + j + 1,
                row * 4 + j + 1
            ));
        }
    }
    let mut mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    let middle = mesh
        .vertices
        .iter()
        .filter_map(|(&v, p)| (p[0].abs() == 2. && p[1].abs() == 2.).then_some(v))
        .collect::<Vec<_>>();
    for v in &middle {
        mesh.vertices.get_mut(v).unwrap()[2] = height;
    }
    for (&id, f) in &mut mesh.faces {
        f.material = 7;
        f.shading = FaceShading::Smooth;
        f.quad_diagonal = Some(if id.0 % 2 == 0 {
            QuadDiagonal::ZeroTwo
        } else {
            QuadDiagonal::OneThree
        });
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| {
                let p = mesh.vertices[v];
                [p[0] / 8. + 0.5, p[1] / 8. + 0.5]
            })
            .collect();
        mesh.game_attributes.uv1.insert(
            id,
            f.corner_uvs.iter().map(|p| p.map(|x| x * 0.5)).collect(),
        );
        mesh.game_attributes.colors.insert(
            id,
            f.vertices
                .iter()
                .map(|v| {
                    let p = mesh.vertices[v];
                    [p[0] / 8. + 0.5, p[1] / 8. + 0.5, 0.25, 1.]
                })
                .collect(),
        );
    }
    let edges = mesh
        .edges
        .iter()
        .filter_map(|(&id, e)| e.vertices.iter().all(|v| middle.contains(v)).then_some(id))
        .collect();
    validate(&mesh).unwrap();
    (mesh, edges, middle)
}
fn run(source: &PolyMesh, edges: &[EdgeId], error: f64) -> OperationPlan {
    plan(
        source,
        &Operation::QuadStripRemove {
            edges: edges.to_vec(),
            params: Params {
                max_surface_error: error,
            },
        },
    )
    .unwrap()
}
fn rejects(source: &PolyMesh, edges: &[EdgeId], error: f64) -> bool {
    quad_strip_remove::build(
        source,
        edges,
        &Params {
            max_surface_error: error,
        },
    )
    .is_err()
}
fn area(mesh: &PolyMesh) -> f64 {
    let t = triangulate(mesh).unwrap();
    t.mesh
        .triangles
        .iter()
        .map(|triangle| {
            let [a, b, c] = triangle.map(|i| t.mesh.positions[i as usize].map(f64::from));
            ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])) * 0.5
        })
        .sum()
}

#[test]
fn coplanar_row_removal_is_zero_error_and_retains_exact_boundaries_and_fields() {
    let (mut source, edges, middle) = fixture(0., false);
    for e in source.edges.values_mut() {
        if !e.vertices.iter().any(|v| middle.contains(v)) {
            e.seam = true;
            e.crease = 0.625;
        }
    }
    let p = run(&source, &edges, 0.);
    let out = evaluate_reference(&p).unwrap();
    validate(&out).unwrap();
    assert_eq!(
        (out.vertices.len(), out.edges.len(), out.faces.len()),
        (8, 12, 4)
    );
    assert_eq!(area(&out), 32.);
    assert_eq!(p.output_roles["faces"], p.output_roles["strip"]);
    assert_eq!(p.vertex_roles["boundary"].len(), 8);
    assert_eq!(p.edge_roles["boundary"].len(), 8);
    assert_eq!(p.edge_roles["rails"].len(), 4);
    for v in &middle {
        assert!(!out.vertices.contains_key(v));
    }
    for v in &p.vertex_roles["boundary"] {
        assert_eq!(out.vertices[v], source.vertices[v]);
    }
    for e in &p.edge_roles["boundary"] {
        assert_eq!(out.edges[e], source.edges[e]);
    }
    for (&id, face) in &out.faces {
        assert!(face.quad_diagonal.is_some());
        assert_eq!((face.material, face.shading), (7, FaceShading::Smooth));
        assert_eq!(p.provenance[&id].len(), 2);
        for (i, v) in face.vertices.iter().enumerate() {
            let parent = p.provenance[&id]
                .iter()
                .find(|id| source.faces[id].vertices.contains(v))
                .unwrap();
            let j = source.faces[parent]
                .vertices
                .iter()
                .position(|x| x == v)
                .unwrap();
            assert_eq!(face.corner_uvs[i], source.faces[parent].corner_uvs[j]);
            assert_eq!(
                out.game_attributes.uv1[&id][i],
                source.game_attributes.uv1[parent][j]
            );
            assert_eq!(
                out.game_attributes.colors[&id][i],
                source.game_attributes.colors[parent][j]
            );
        }
    }
    let mut shuffled = edges.clone();
    shuffled.reverse();
    assert_eq!(run(&source, &shuffled, 0.), p);
}

#[test]
fn curved_piecewise_surface_accepts_exact_bound_and_rejects_smaller_bound_atomically() {
    let (source, edges, _) = fixture(0.25, false);
    let before = source.clone();
    // Every old triangle is a graph between z=0 at an outer ring and z=.25
    // at the middle ring. The new strip is exactly z=0, independently proving
    // the maximum bidirectional surface distance is .25.
    let p = run(&source, &edges, 0.25);
    let out = evaluate_reference(&p).unwrap();
    assert!(out.vertices.values().all(|p| p[2] == 0.));
    assert!(rejects(&source, &edges, f64::from(0.25f32) - 1e-12));
    assert_eq!(source, before);
    assert!(rejects(&source, &edges, 0.));
    assert!(rejects(&source, &edges, f64::NAN));
    assert!(rejects(&source, &edges, -1.));
}

#[test]
fn warped_explicit_quads_remove_inside_a_larger_sheet_and_subdivide_twice() {
    let (mut source, edges, middle) = fixture(0.125, true);
    // Curvature across all rings creates genuinely warped explicit quads.
    for p in source.vertices.values_mut() {
        p[2] += p[0] * p[1] * 0.015625;
    }
    validate(&source).unwrap();
    assert!(source.faces.values().any(|f| {
        let a = source.vertices[&f.vertices[0]];
        let b = source.vertices[&f.vertices[1]];
        let c = source.vertices[&f.vertices[2]];
        let d = source.vertices[&f.vertices[3]];
        let ab = std::array::from_fn::<_, 3, _>(|k| f64::from(b[k] - a[k]));
        let ac = std::array::from_fn::<_, 3, _>(|k| f64::from(c[k] - a[k]));
        let ad = std::array::from_fn::<_, 3, _>(|k| f64::from(d[k] - a[k]));
        let n = [
            ab[1] * ac[2] - ab[2] * ac[1],
            ab[2] * ac[0] - ab[0] * ac[2],
            ab[0] * ac[1] - ab[1] * ac[0],
        ];
        (0..3).map(|k| n[k] * ad[k]).sum::<f64>().abs() > 1e-5
    }));
    assert!(rejects(&source, &edges, 0.01));
    let p = run(&source, &edges, 0.5);
    let mut out = evaluate_reference(&p).unwrap();
    assert_eq!(out.faces.len(), 8);
    for (&id, f) in &source.faces {
        if !f.vertices.iter().any(|v| middle.contains(v)) {
            assert_eq!(out.faces[&id], *f);
        }
    }
    for _ in 0..2 {
        let faces = out.faces.keys().copied().collect();
        out = evaluate_reference(&plan(&out, &Operation::Subdivide { faces }).unwrap()).unwrap();
        validate(&out).unwrap();
        assert!(out.faces.values().all(|f| f.vertices.len() == 4));
    }
    assert_eq!(out.faces.len(), 128);
}

#[test]
fn protected_edges_metadata_discontinuities_and_invalid_rows_reject() {
    let (source, edges, middle) = fixture(0., false);
    for seam in [true, false] {
        let mut altered = source.clone();
        let e = altered
            .edges
            .values_mut()
            .find(|e| {
                e.vertices.contains(&middle[0])
                    && !edges
                        .iter()
                        .any(|id| source.edges[id].vertices == e.vertices)
            })
            .unwrap();
        if seam {
            e.seam = true;
        } else {
            e.crease = 0.5;
        }
        assert!(rejects(&altered, &edges, 1.));
    }
    for channel in 0..5 {
        let mut altered = source.clone();
        let id = *altered.faces.keys().next().unwrap();
        let f = altered.faces.get_mut(&id).unwrap();
        match channel {
            0 => f.material += 1,
            1 => f.shading = FaceShading::Flat,
            2 => f.corner_uvs.iter_mut().for_each(|v| v[0] += 0.1),
            3 => {
                altered.game_attributes.uv1.remove(&id);
            }
            _ => altered
                .game_attributes
                .colors
                .get_mut(&id)
                .unwrap()
                .iter_mut()
                .for_each(|c| c[2] = 0.5),
        }
        assert!(rejects(&altered, &edges, 1.));
    }
    assert!(rejects(&source, &edges[..3], 1.));
    let mut duplicate = edges.clone();
    duplicate[1] = duplicate[0];
    assert!(rejects(&source, &duplicate, 1.));
    let outer = source
        .edges
        .iter()
        .filter_map(|(&id, e)| {
            e.vertices
                .iter()
                .all(|v| source.vertices[v][0].abs() == 3. && source.vertices[v][1].abs() == 3.)
                .then_some(id)
        })
        .collect::<Vec<_>>();
    assert!(rejects(&source, &outer, 1.));
    let mut extraordinary = source.clone();
    // Triangulating an incident quad creates a third face at selected vertices.
    let f = *extraordinary.faces.keys().next().unwrap();
    extraordinary = evaluate_reference(
        &plan(
            &extraordinary,
            &Operation::TriangulateFaces { faces: vec![f] },
        )
        .unwrap(),
    )
    .unwrap();
    assert!(rejects(&extraordinary, &edges, 1.));
}

#[test]
fn source_precision_guard_rejects_large_translated_small_features() {
    let (mut source, edges, _) = fixture(0., false);
    for p in source.vertices.values_mut() {
        p[2] = 1e9;
    }
    assert!(rejects(&source, &edges, 1.));
}
