use mesh_model::{
    quad_region_inset::{self, Params},
    *,
};
fn source() -> PolyMesh {
    let mut mesh = obj::import_obj(
        "v 0 0 0\nv 1 0 0\nv 2 0 0\nv 0 1 0\nv 1 1 0\nv 2 1 0\nf 1 2 5 4\nf 2 3 6 5\n",
        &obj::ImportOptions::default(),
        1,
    )
    .unwrap()
    .mesh;
    for f in mesh.faces.values_mut() {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| [mesh.vertices[v][0], mesh.vertices[v][1]])
            .collect();
    }
    mesh
}
fn params() -> Params {
    Params {
        boundary_anchor: [0., 0., 0.],
        anchor_tolerance: 0.001,
        rings: vec![
            vec![
                [0.1, 0.1, -0.05],
                [1., 0.1, -0.05],
                [1.9, 0.1, -0.05],
                [1.9, 0.9, -0.05],
                [1., 0.9, -0.05],
                [0.1, 0.9, -0.05],
            ],
            vec![
                [0.2, 0.2, -0.1],
                [1., 0.2, -0.1],
                [1.8, 0.2, -0.1],
                [1.8, 0.8, -0.1],
                [1., 0.8, -0.1],
                [0.2, 0.8, -0.1],
            ],
        ],
    }
}
#[test]
fn two_quad_recess_retains_cap_graph_boundary_and_independent_area_counts() {
    let source = source();
    let faces = source.faces.keys().copied().collect::<Vec<_>>();
    let plan = quad_region_inset::build(&source, &faces, &params()).unwrap();
    let mesh = evaluate_reference(&plan).unwrap();
    validate(&mesh).unwrap();
    assert_eq!(
        (mesh.vertices.len(), mesh.edges.len(), mesh.faces.len()),
        (18, 31, 14)
    );
    assert_eq!(plan.output_roles["cap"].len(), 2);
    assert_eq!(plan.output_roles["band"].len(), 12);
    assert_eq!(plan.edge_roles["loop_0"].len(), 6);
    for (&v, &p) in &source.vertices {
        assert_eq!(mesh.vertices[&v], p);
    }
    for (&e, edge) in &source.edges {
        if edge
            .vertices
            .iter()
            .all(|v| plan.vertex_roles["outer"].contains(v))
            && plan.edge_roles["outer"].contains(&e)
        {
            assert_eq!(&mesh.edges[&e], edge);
        }
    }
    let cap = &plan.output_roles["cap"];
    let a = &mesh.faces[&cap[0]].vertices;
    let b = &mesh.faces[&cap[1]].vertices;
    assert_eq!(a.iter().filter(|v| b.contains(v)).count(), 2);
    let mut area = 0.;
    for id in cap {
        let f = &mesh.faces[id];
        for i in 0..4 {
            let a = mesh.vertices[&f.vertices[i]];
            let b = mesh.vertices[&f.vertices[(i + 1) % 4]];
            area += (a[0] * b[1] - b[0] * a[1]) * 0.5;
        }
    }
    assert!((area - 0.96).abs() < 1e-6);
    assert!(
        cap.iter()
            .flat_map(|f| &mesh.faces[f].vertices)
            .all(|v| mesh.vertices[v][2] == -0.1)
    );
}
#[test]
fn curved_multiquad_patch_and_rejections() {
    let mut source = source();
    for p in source.vertices.values_mut() {
        p[2] = 0.2 * p[0] * p[1];
    }
    let faces = source.faces.keys().copied().collect::<Vec<_>>();
    let mut p = params();
    for ring in &mut p.rings {
        for v in ring {
            v[2] += 0.2 * v[0] * v[1];
        }
    }
    let plan = quad_region_inset::build(&source, &faces, &p).unwrap();
    validate(&evaluate_reference(&plan).unwrap()).unwrap();
    assert_eq!(plan.output_roles["cap"].len(), 2);
    let mut bad = p.clone();
    bad.rings[0].pop();
    assert!(quad_region_inset::build(&source, &faces, &bad).is_err());
    let mut bad = p.clone();
    bad.rings[1].reverse();
    assert!(quad_region_inset::build(&source, &faces, &bad).is_err());
    let mut bad = p.clone();
    bad.rings[0][0][0] = f32::NAN;
    assert!(quad_region_inset::build(&source, &faces, &bad).is_err());
    let mut bad = p.clone();
    bad.anchor_tolerance = 10.;
    assert!(quad_region_inset::build(&source, &faces, &bad).is_err());
    assert!(quad_region_inset::build(&source, &[faces[0], faces[0]], &p).is_err());
    let inner = source
        .edges
        .values_mut()
        .find(|e| {
            let a = source.vertices[&e.vertices[0]];
            let b = source.vertices[&e.vertices[1]];
            a[0] == 1. && b[0] == 1.
        })
        .unwrap();
    inner.crease = 0.5;
    assert!(quad_region_inset::build(&source, &faces, &p).is_err());
}
#[test]
fn cap_fields_sample_affine_source_channels_and_retain_shared_outside_face() {
    let mut mesh=obj::import_obj("v 0 0 0\nv 1 0 0\nv 2 0 0\nv 3 0 0\nv 0 1 0\nv 1 1 0\nv 2 1 0\nv 3 1 0\nf 1 2 6 5\nf 2 3 7 6\nf 3 4 8 7\n",&obj::ImportOptions::default(),1).unwrap().mesh;
    for (&id, f) in &mut mesh.faces {
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| [mesh.vertices[v][0], mesh.vertices[v][1]])
            .collect();
        f.material = 7;
        f.shading = FaceShading::Smooth;
        mesh.game_attributes.uv1.insert(
            id,
            f.corner_uvs
                .iter()
                .map(|p| [p[0] * 0.5, p[1] * 0.5])
                .collect(),
        );
        mesh.game_attributes.colors.insert(
            id,
            f.corner_uvs
                .iter()
                .map(|p| [p[0] / 3., p[1], 0.25, 1.])
                .collect(),
        );
    }
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let outside = faces[2];
    let plan = quad_region_inset::build(&mesh, &faces[..2], &params()).unwrap();
    let result = evaluate_reference(&plan).unwrap();
    assert_eq!(result.faces[&outside], mesh.faces[&outside]);
    assert_eq!(
        result.game_attributes.uv1[&outside],
        mesh.game_attributes.uv1[&outside]
    );
    for id in &plan.output_roles["faces"] {
        let f = &result.faces[id];
        assert_eq!(f.material, 7);
        assert_eq!(f.shading, FaceShading::Smooth);
        for (i, v) in f.vertices.iter().enumerate() {
            let p = result.vertices[v];
            assert!((f.corner_uvs[i][0] - p[0]).abs() < 1e-6);
            assert!((f.corner_uvs[i][1] - p[1]).abs() < 1e-6);
            assert!((result.game_attributes.uv1[id][i][0] - p[0] * 0.5).abs() < 1e-6);
            assert!((result.game_attributes.colors[id][i][1] - p[1]).abs() < 1e-6);
        }
    }
    let mut bad = mesh.clone();
    bad.faces.get_mut(&faces[1]).unwrap().corner_uvs[0] = [99., 99.];
    assert!(quad_region_inset::build(&bad, &faces[..2], &params()).is_err());
}
#[test]
fn curved_four_quad_cap_keeps_its_interior_vertex_and_valence() {
    let mut text = String::new();
    for y in 0..3 {
        for x in 0..3 {
            text.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for y in 0..2 {
        for x in 0..2 {
            let a = y * 3 + x + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 4, a + 3));
        }
    }
    let mut mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for p in mesh.vertices.values_mut() {
        p[2] = 0.1 * p[0] * p[1];
    }
    for f in mesh.faces.values_mut() {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| [mesh.vertices[v][0], mesh.vertices[v][1]])
            .collect();
    }
    let mut p = Params {
        boundary_anchor: [0., 0., 0.],
        anchor_tolerance: 0.001,
        rings: vec![],
    };
    for r in [0.9, 0.7] {
        p.rings.push(
            [
                (0., 0.),
                (1., 0.),
                (2., 0.),
                (2., 1.),
                (2., 2.),
                (1., 2.),
                (0., 2.),
                (0., 1.),
            ]
            .map(|(x, y)| {
                let x = 1. + r * (x - 1.);
                let y = 1. + r * (y - 1.);
                [x, y, 0.1 * x * y - 0.05]
            })
            .to_vec(),
        );
    }
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let plan = quad_region_inset::build(&mesh, &faces, &p).unwrap();
    let result = evaluate_reference(&plan).unwrap();
    assert_eq!(plan.output_roles["cap"].len(), 4);
    let center = *result
        .vertices
        .iter()
        .find(|(_, p)| **p == [1., 1., 0.1])
        .unwrap()
        .0;
    assert_eq!(
        plan.output_roles["cap"]
            .iter()
            .filter(|id| result.faces[id].vertices.contains(&center))
            .count(),
        4
    );
    validate(&result).unwrap();
}
