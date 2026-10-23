use mesh_model::{irregular_quad_fill::*, quad_junction::QuadJunctionTopology, *};

fn ring_points() -> Vec<[f32; 3]> {
    vec![
        [0., 0., 0.],
        [1., -0.3, 0.],
        [2., 0., 0.],
        [2.2, 1., 0.],
        [1.3, 2., 0.],
        [0., 1.2, 0.],
    ]
}
fn fixture() -> (PolyMesh, Vec<EdgeId>) {
    let points = ring_points();
    let mut obj = String::new();
    for p in points.iter().copied().chain(
        points
            .iter()
            .map(|p| [1. + (p[0] - 1.) * 1.6, 0.8 + (p[1] - 0.8) * 1.6, 0.]),
    ) {
        obj.push_str(&format!("v {} {} {}\n", p[0], p[1], p[2]));
    }
    for i in 0..6 {
        let j = (i + 1) % 6;
        obj.push_str(&format!("f {} {} {} {}\n", i + 1, i + 7, j + 7, j + 1));
    }
    let mut mesh = obj::import_obj(&obj, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    let inner = mesh
        .vertices
        .iter()
        .filter_map(|(&v, p)| points.contains(p).then_some(v))
        .collect::<std::collections::BTreeSet<_>>();
    let edges = mesh
        .edges
        .iter()
        .filter_map(|(&id, e)| e.vertices.iter().all(|v| inner.contains(v)).then_some(id))
        .collect::<Vec<_>>();
    for (&id, f) in &mut mesh.faces {
        f.material = 8;
        f.shading = FaceShading::Smooth;
        // Deliberately discontinuous adjacent charts: no source samples move.
        f.corner_uvs
            .iter_mut()
            .for_each(|p| p[0] += id.0 as f32 * 0.01);
        mesh.game_attributes
            .uv1
            .insert(id, f.corner_uvs.iter().map(|p| [p[1], p[0]]).collect());
        mesh.game_attributes
            .colors
            .insert(id, vec![[0.2, 0.3, 0.4, 1.]; 4]);
    }
    for (i, id) in edges.iter().enumerate() {
        let e = mesh.edges.get_mut(id).unwrap();
        e.seam = i % 2 == 0;
        e.crease = 0.25;
    }
    (mesh, edges)
}
fn params() -> IrregularQuadFillPatch {
    IrregularQuadFillPatch {
        boundary_anchor: [0., 0., 0.],
        anchor_tolerance: 1e-4,
        projection_normal: [0., 0., 1.],
        interior_points: vec![[1., 0.8, 0.]],
        topology: QuadJunctionTopology::Authored {
            quads: vec![[6, 0, 1, 2], [6, 2, 3, 4], [6, 4, 5, 0]],
        },
        material: 12,
        reference: None,
    }
}
fn area(mesh: &PolyMesh, ids: &[FaceId]) -> f64 {
    ids.iter()
        .map(|id| {
            let q = &mesh.faces[id].vertices;
            (0..q.len())
                .map(|i| {
                    let a = mesh.vertices[&q[i]];
                    let b = mesh.vertices[&q[(i + 1) % q.len()]];
                    f64::from(a[0]) * f64::from(b[1]) - f64::from(b[0]) * f64::from(a[1])
                })
                .sum::<f64>()
                * 0.5
        })
        .sum()
}

#[test]
fn unequal_sides_fill_with_authored_pole_preserves_neighbors_and_fields() {
    // Four authored semantic sides have 2,1,1,2 samples: opposite counts differ.
    // Three quads meet at the explicit center, terminating one edge flow.
    let (source, edges) = fixture();
    let plan = build(&source, &edges, &params()).unwrap();
    let mesh = evaluate_reference(&plan).unwrap();
    validate(&mesh).unwrap();
    assert_eq!(
        (mesh.vertices.len(), mesh.edges.len(), mesh.faces.len()),
        (13, 21, 9)
    );
    assert_eq!(plan.vertex_roles["poles_3"], plan.vertex_roles["interior"]);
    assert_eq!(plan.vertex_roles["poles_5"].len(), 0);
    assert_eq!(plan.edge_roles["boundary"].len(), 6);
    assert_eq!(plan.edge_roles["interior"].len(), 3);
    // Independent shoelace result from the six authored boundary coordinates.
    assert!((area(&mesh, &plan.output_roles["fill"]) - 3.63).abs() < 1e-6);
    for (id, p) in &source.vertices {
        assert_eq!(mesh.vertices[id], *p);
    }
    for (id, e) in &source.edges {
        assert_eq!(mesh.edges[id], *e);
    }
    for (id, f) in &source.faces {
        assert_eq!(mesh.faces[id], *f);
        assert_eq!(mesh.game_attributes.uv1[id], source.game_attributes.uv1[id]);
        assert_eq!(
            mesh.game_attributes.colors[id],
            source.game_attributes.colors[id]
        );
    }
    for id in &plan.output_roles["fill"] {
        assert_eq!(mesh.faces[id].material, 12);
        assert_eq!(mesh.game_attributes.uv1[id], mesh.faces[id].corner_uvs);
        assert_eq!(mesh.game_attributes.colors[id], vec![[1.; 4]; 4]);
        assert_eq!(plan.provenance[id].len(), 6);
    }
    for v in &plan.vertex_roles["poles_3"] {
        assert_eq!(
            mesh.edges
                .values()
                .filter(|e| e.vertices.contains(v))
                .count(),
            3
        );
    }
}

#[test]
fn optional_reference_projects_only_interior_guide() {
    let (source, edges) = fixture();
    let mut p = params();
    p.interior_points[0][2] = 0.02;
    // Explicit reference is independent of the annular source's empty interior.
    let reference = obj::import_obj(
        "v -1 -1 0\nv 3 -1 0\nv 3 3 0\nv -1 3 0\nf 1 2 3 4\n",
        &obj::ImportOptions::default(),
        1,
    )
    .unwrap()
    .mesh;
    p.reference = Some(character_topology::ReferenceSurface {
        faces: reference.faces.keys().copied().collect(),
        mesh: reference,
        max_distance: 0.03,
    });
    let plan = build(&source, &edges, &p).unwrap();
    for v in &plan.vertex_roles["boundary"] {
        assert_eq!(plan.topology.vertices[v], source.vertices[v]);
    }
    assert_eq!(
        plan.topology.vertices[&plan.vertex_roles["interior"][0]],
        [1., 0.8, 0.]
    );
    p.reference.as_mut().unwrap().max_distance = 0.01;
    assert!(build(&source, &edges, &p).is_err());
}

#[test]
fn bad_layouts_geometry_channels_and_selection_reject_atomically() {
    let (source, edges) = fixture();
    let mut cases = vec![];
    let mut p = params();
    p.interior_points[0] = [4., 4., 0.];
    cases.push(p);
    let mut p = params();
    p.interior_points[0] = [1., -0.3, 0.];
    cases.push(p);
    let mut p = params();
    p.projection_normal = [0., 0., -1.];
    cases.push(p);
    let mut p = params();
    p.projection_normal = [0., 0., 2.];
    cases.push(p);
    let mut p = params();
    p.interior_points.push([0.5, 0.5, 0.]);
    cases.push(p);
    let mut p = params();
    p.boundary_anchor = [0.5, 0., 0.];
    p.anchor_tolerance = 1.;
    cases.push(p);
    // A bowtie has four distinct indices but reverses its projected corners.
    let mut p = params();
    p.topology = QuadJunctionTopology::Authored {
        quads: vec![[6, 0, 2, 1], [6, 2, 3, 4], [6, 4, 5, 0]],
    };
    cases.push(p);
    // Missing cell, duplicate face, invalid index, and disconnected extra disk.
    for quads in [
        vec![[6, 0, 1, 2], [6, 2, 3, 4]],
        vec![[6, 0, 1, 2], [6, 0, 1, 2], [6, 2, 3, 4], [6, 4, 5, 0]],
        vec![[7, 0, 1, 2], [6, 2, 3, 4], [6, 4, 5, 0]],
    ] {
        let mut p = params();
        p.topology = QuadJunctionTopology::Authored { quads };
        cases.push(p);
    }
    let saved = source.clone();
    for p in cases {
        assert!(build(&source, &edges, &p).is_err());
        assert_eq!(source, saved);
    }
    assert!(build(&source, &edges[..5], &params()).is_err());
    let mut duplicate = edges.clone();
    duplicate[0] = duplicate[1];
    assert!(build(&source, &duplicate, &params()).is_err());
    let mut missing = source.clone();
    missing.game_attributes.uv1.pop_first();
    assert!(build(&missing, &edges, &params()).is_err());
    let mut missing = source.clone();
    missing.game_attributes.colors.pop_first();
    assert!(build(&missing, &edges, &params()).is_err());
}

#[test]
fn nonconvex_cell_and_unresolved_f32_scale_reject() {
    let (source, edges) = fixture();
    let mut p = params();
    p.interior_points[0] = [0.1, 1.1, 0.];
    let error = build(&source, &edges, &p).unwrap_err();
    assert!(error.to_string().contains("convex"), "{error}");
    let mut translated = source.clone();
    for p in translated.vertices.values_mut() {
        p[2] = 1e9;
    }
    let mut p = params();
    p.boundary_anchor[2] = 1e9;
    p.interior_points[0][2] = 1e9;
    let error = build(&translated, &edges, &p).unwrap_err();
    assert!(error.to_string().contains("f32"), "{error}");
}

#[test]
fn unknown_fields_reject() {
    let mut value = serde_json::to_value(params()).unwrap();
    value["infer_topology"] = serde_json::json!(true);
    assert!(serde_json::from_value::<IrregularQuadFillPatch>(value).is_err());
}
