use mesh_model::*;

fn housing(n: usize) -> PolyMesh {
    let mut ring = vec![];
    for i in 0..n {
        ring.push([-1. + 2. * i as f32 / n as f32, -1.]);
    }
    for i in 0..n {
        ring.push([1., -1. + 2. * i as f32 / n as f32]);
    }
    for i in 0..n {
        ring.push([1. - 2. * i as f32 / n as f32, 1.]);
    }
    for i in 0..n {
        ring.push([-1., 1. - 2. * i as f32 / n as f32]);
    }
    let len = ring.len();
    let mut obj = String::new();
    for z in [0., -1.] {
        for [x, y] in &ring {
            let z = if z == 0. { 0.2 * x * y } else { z };
            obj.push_str(&format!("v {x} {y} {z}\n"));
        }
    }
    obj.push_str("v 0 0 -1\n");
    for i in 0..len {
        let j = (i + 1) % len;
        obj.push_str(&format!(
            "f {} {} {} {}\n",
            len + i + 1,
            len + j + 1,
            j + 1,
            i + 1
        ));
        obj.push_str(&format!(
            "f {} {} {}\n",
            2 * len + 1,
            len + j + 1,
            len + i + 1
        ));
    }
    obj::import_obj(&obj, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh
}
fn boundary(mesh: &PolyMesh) -> Vec<EdgeId> {
    mesh.edges
        .iter()
        .filter_map(|(&id, e)| {
            e.vertices
                .iter()
                .all(|v| {
                    (mesh.vertices[v][2] - 0.2 * mesh.vertices[v][0] * mesh.vertices[v][1]).abs()
                        < 1e-6
                })
                .then_some(id)
        })
        .collect()
}
fn operation(mesh: &PolyMesh, bulge: [f32; 3], tangents: [[f32; 3]; 4]) -> Operation {
    Operation::NonplanarQuadFill {
        edges: boundary(mesh),
        params: NonplanarQuadFillParameters {
            corners: [
                [-1., -1., 0.2],
                [1., -1., -0.2],
                [1., 1., 0.2],
                [-1., 1., -0.2],
            ],
            projection_normal: [0., 0., 1.],
            anchor_tolerance: 0.01,
            bulge,
            tangents,
            material: 9,
        },
    }
}
fn nearest(mesh: &PolyMesh, x: f32, y: f32) -> [f32; 3] {
    *mesh
        .vertices
        .values()
        .find(|p| p[0] == x && p[1] == y && p[2] > -0.9)
        .unwrap()
}
#[test]
fn independent_bulge_and_tangent_controls_close_body_and_keep_entire_boundary() {
    let source = housing(4);
    let before = source.clone();
    let tangents = [[0., 0., 0.8], [0., 0., 0.4], [0., 0., 0.2], [0., 0., 0.6]];
    let p = plan(&source, &operation(&source, [0., 0., 0.3], tangents)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(p.output_roles["fill"].len(), 16);
    assert_eq!(p.vertex_roles["interior"].len(), 9);
    assert_eq!(p.edge_roles["boundary"].len(), 16);
    // The center receives exactly the bulge; all tangent bases vanish there.
    assert!((nearest(&out, 0., 0.)[2] - 0.3).abs() < 1e-6);
    // u=1/2,v=1/4: center bubble=9/16; bottom/top bases=9/128,-3/128.
    let expected = 0.3 * 9. / 16. + 0.8 * 9. / 128. - 0.2 * 3. / 128.;
    assert!((nearest(&out, 0., -0.5)[2] - expected).abs() < 1e-6);
    for (id, v) in &source.vertices {
        assert_eq!(out.vertices[id], *v);
    }
    for (id, f) in &source.faces {
        assert_eq!(out.faces[id], *f);
    }
    for (id, e) in &source.edges {
        assert_eq!(out.edges[id], *e);
    }
    for e in out.edges.values() {
        let count = out
            .faces
            .values()
            .filter(|f| {
                f.boundary_corner_pairs()
                    .unwrap()
                    .into_iter()
                    .any(|(i, j)| {
                        let pair = [f.vertices[i], f.vertices[j]];
                        pair.contains(&e.vertices[0]) && pair.contains(&e.vertices[1])
                    })
            })
            .count();
        assert_eq!(count, 2);
    }
    assert_eq!(source, before);
    validate(&out).unwrap();
}
#[test]
fn generated_patch_fields_are_explicit_and_source_fields_exact() {
    let mut source = housing(4);
    for (&id, f) in &source.faces {
        source.game_attributes.uv1.insert(id, f.corner_uvs.clone());
        source
            .game_attributes
            .colors
            .insert(id, vec![[0.2, 0.3, 0.4, 1.]; f.vertices.len()]);
    }
    let p = plan(&source, &operation(&source, [0., 0., 0.2], [[0.; 3]; 4])).unwrap();
    let out = evaluate_reference(&p).unwrap();
    for id in &p.output_roles["fill"] {
        assert_eq!(out.faces[id].material, 9);
        assert_eq!(out.faces[id].quad_diagonal, Some(QuadDiagonal::ZeroTwo));
        assert_eq!(out.game_attributes.uv1[id], out.faces[id].corner_uvs);
        assert_eq!(out.game_attributes.colors[id], vec![[1.; 4]; 4]);
        assert!(
            out.faces[id]
                .corner_uvs
                .iter()
                .all(|uv| uv.iter().all(|v| (0. ..=1.).contains(v)))
        );
    }
    for (id, uv) in &source.game_attributes.uv1 {
        assert_eq!(out.game_attributes.uv1[id], *uv);
    }
    for (id, c) in &source.game_attributes.colors {
        assert_eq!(out.game_attributes.colors[id], *c);
    }
}
#[test]
fn anchors_topology_folds_mixed_channels_precision_and_budgets_reject() {
    let source = housing(4);
    let before = source.clone();
    let good = operation(&source, [0., 0., 0.2], [[0.; 3]; 4]);
    let mut wrong = good.clone();
    if let Operation::NonplanarQuadFill {
        params: NonplanarQuadFillParameters { corners, .. },
        ..
    } = &mut wrong
    {
        corners.swap(1, 3);
    }
    let mut ambiguous = good.clone();
    if let Operation::NonplanarQuadFill {
        params: NonplanarQuadFillParameters {
            anchor_tolerance, ..
        },
        ..
    } = &mut ambiguous
    {
        *anchor_tolerance = 2.;
    }
    let mut duplicate = good.clone();
    if let Operation::NonplanarQuadFill { edges, .. } = &mut duplicate {
        edges.push(edges[0]);
    }
    for op in [
        wrong,
        ambiguous,
        duplicate,
        operation(&source, [20., 0., 0.], [[0.; 3]; 4]),
        operation(&source, [f32::MAX, 0., 0.], [[0.; 3]; 4]),
    ] {
        assert!(plan(&source, &op).is_err());
        assert_eq!(source, before);
    }
    let mut mixed = source.clone();
    let f = *mixed.faces.keys().next().unwrap();
    mixed
        .game_attributes
        .uv1
        .insert(f, mixed.faces[&f].corner_uvs.clone());
    assert!(plan(&mixed, &operation(&mixed, [0., 0., 0.2], [[0.; 3]; 4])).is_err());
    let mut planar = source.clone();
    for p in planar.vertices.values_mut() {
        if p[2] > -0.9 {
            p[2] = 0.;
        }
    }
    let mut planar_op = operation(&source, [0., 0., 0.2], [[0.; 3]; 4]);
    if let Operation::NonplanarQuadFill {
        params: parameters, ..
    } = &mut planar_op
    {
        for p in &mut parameters.corners {
            p[2] = 0.;
        }
    }
    assert!(plan(&planar, &planar_op).is_ok());
    let mut reverse = good.clone();
    if let Operation::NonplanarQuadFill {
        params: parameters, ..
    } = &mut reverse
    {
        parameters.projection_normal = [0., 0., -1.];
    }
    assert!(plan(&source, &reverse).is_err());
    let source = housing(1);
    assert!(plan(&source, &operation(&source, [0.; 3], [[0.; 3]; 4])).is_err());
}
#[test]
fn uncancelled_controls_and_source_budget_reject_before_geometry_work() {
    let source = housing(4);
    let result = plan(&source, &operation(&source, [0., 0., 1e10], [[0.; 3]; 4]));
    assert!(result.unwrap_err().to_string().contains("conditioning"));
    let mut oversized = source.clone();
    // These deliberately invalid entries must never reach geometry validation.
    let face = source.faces.values().next().unwrap().clone();
    for i in 0..4097 {
        oversized.faces.insert(FaceId(1_000_000 + i), face.clone());
    }
    let error = plan(&oversized, &operation(&source, [0.; 3], [[0.; 3]; 4])).unwrap_err();
    assert!(error.to_string().contains("source exceeds"));
}
#[test]
fn independent_spatial_coons_saddle_and_projection_contract() {
    let source = housing(4);
    let p = plan(&source, &operation(&source, [0.; 3], [[0.; 3]; 4])).unwrap();
    let mesh = evaluate_reference(&p).unwrap();
    // Four noncoplanar corners: the mixed finite difference is 0.8.
    assert!(
        (source
            .vertices
            .values()
            .filter(|p| p[0] == 1. && p[1] == 1.)
            .map(|p| p[2])
            .fold(f32::NEG_INFINITY, f32::max)
            - 0.2)
            .abs()
            < 1e-6
    );
    for id in &p.vertex_roles["interior"] {
        let [x, y, z] = mesh.vertices[id];
        assert!((z - 0.2 * x * y).abs() < 1e-6);
    }
    let mut op = operation(&source, [0.; 3], [[0.; 3]; 4]);
    if let Operation::NonplanarQuadFill { params, .. } = &mut op {
        params.projection_normal = [0., 0., 2.];
    }
    assert!(plan(&source, &op).is_err());
    let mut op = operation(&source, [0.; 3], [[0.; 3]; 4]);
    if let Operation::NonplanarQuadFill { params, .. } = &mut op {
        params.corners[1] = [0.5, -1., -0.1];
    }
    assert!(plan(&source, &op).is_err());
}
