use mesh_model::*;
fn solid(p: Primitive, offset: [f32; 3]) -> PolyMesh {
    let m =
        evaluate_reference(&plan(&PolyMesh::default(), &Operation::Primitive(p)).unwrap()).unwrap();
    evaluate_reference(
        &plan(
            &m,
            &Operation::Transform {
                vertices: m.vertices.keys().copied().collect(),
                matrix: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
                offset,
            },
        )
        .unwrap(),
    )
    .unwrap()
}
fn cube(size: f32, offset: [f32; 3]) -> PolyMesh {
    solid(Primitive::Box { size: [size; 3] }, offset)
}
fn volume(m: &PolyMesh) -> f64 {
    let t = triangulate(m).unwrap();
    t.mesh
        .triangles
        .iter()
        .map(|f| {
            let p = f.map(|i| t.mesh.positions[i as usize].map(f64::from));
            (p[0][0] * (p[1][1] * p[2][2] - p[1][2] * p[2][1])
                + p[0][1] * (p[1][2] * p[2][0] - p[1][0] * p[2][2])
                + p[0][2] * (p[1][0] * p[2][1] - p[1][1] * p[2][0]))
                / 6.
        })
        .sum()
}

fn apply(a: &PolyMesh, b: PolyMesh, kind: BooleanKind) -> PolyMesh {
    evaluate_reference(
        &plan(
            a,
            &Operation::BooleanSolid {
                kind,
                operand: Box::new(b),
                operand_roles: Default::default(),
            },
        )
        .unwrap(),
    )
    .unwrap()
}
#[test]
fn concave_and_nested_cavity_sources_compose_with_independent_volumes() {
    let a = cube(2., [0.; 3]);
    let cavity = apply(&a, cube(1., [0.; 3]), BooleanKind::Difference);
    assert!((volume(&cavity) - 7.).abs() < 1e-8);
    let opened = apply(&cavity, cube(1., [0., 0., 0.75]), BooleanKind::Difference);
    assert!((volume(&opened) - 6.5).abs() < 1e-8);
    let l = apply(&a, cube(2., [1., 1., 0.]), BooleanKind::Union);
    assert!((volume(&l) - 14.).abs() < 1e-8);
    let pocket = apply(&l, cube(1., [0.; 3]), BooleanKind::Difference);
    assert!((volume(&pocket) - 13.).abs() < 1e-8);
    let clipped = apply(&pocket, cube(2., [0.; 3]), BooleanKind::Intersection);
    assert!((volume(&clipped) - 7.).abs() < 1e-8);
    // Filling an existing cavity restores the original volume.
    let filled = apply(&cavity, cube(1., [0.; 3]), BooleanKind::Union);
    assert!((volume(&filled) - 8.).abs() < 1e-8);
}
#[test]
fn inward_and_incorrectly_nested_sources_reject_and_legacy_stays_convex_only() {
    let a = cube(2., [0.; 3]);
    let cavity = apply(&a, cube(1., [0.; 3]), BooleanKind::Difference);
    let mut bad = cavity.clone();
    for f in bad.faces.values_mut() {
        if f.vertices
            .iter()
            .all(|v| bad.vertices[v].iter().all(|x| x.abs() <= 0.5))
        {
            f.vertices.reverse();
            f.corner_uvs.reverse();
        }
    }
    validate(&bad).unwrap();
    let op = Operation::BooleanSolid {
        kind: BooleanKind::Difference,
        operand: Box::new(cube(0.25, [0.75, 0., 0.])),
        operand_roles: Default::default(),
    };
    assert!(plan(&bad, &op).unwrap_err().to_string().contains("nesting"));
    let mut inward = a.clone();
    for f in inward.faces.values_mut() {
        f.vertices.reverse();
        f.corner_uvs.reverse();
    }
    assert!(
        plan(&inward, &op)
            .unwrap_err()
            .to_string()
            .contains("nesting")
    );
    assert!(
        plan(
            &cavity,
            &Operation::Boolean {
                kind: BooleanKind::Difference,
                operand: Box::new(cube(0.25, [0.75, 0., 0.]))
            }
        )
        .is_err()
    );
    assert!(
        plan(
            &a,
            &Operation::BooleanSolid {
                kind: BooleanKind::Union,
                operand: Box::new(cavity),
                operand_roles: Default::default()
            }
        )
        .is_err()
    );
}
#[test]
fn operand_roles_and_intersection_edges_have_explicit_origins() {
    let a = cube(2., [0.; 3]);
    let b = cube(1., [0., 0., 1.]);
    let bottom = b
        .faces
        .iter()
        .filter(|(_, f)| f.vertices.iter().all(|v| b.vertices[v][2] == 0.5))
        .map(|(id, _)| *id)
        .collect();
    let p = plan(
        &a,
        &Operation::BooleanSolid {
            kind: BooleanKind::Difference,
            operand: Box::new(b),
            operand_roles: std::collections::BTreeMap::from([("floor".into(), bottom)]),
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert!(!p.output_roles["operand.floor"].is_empty());
    for id in &p.output_roles["operand.floor"] {
        assert!(p.provenance[id].is_empty());
        assert!(
            out.faces[id]
                .vertices
                .iter()
                .all(|v| out.vertices[v][2] == 0.5)
        );
    }
    assert!(!p.edge_roles["intersection"].is_empty());
    for id in &p.edge_roles["intersection"] {
        assert!(
            out.edges[id]
                .vertices
                .iter()
                .all(|v| out.vertices[v][2] == 1.)
        );
    }
}
#[test]
fn boolean_operand_meshes_roundtrip_inside_tagged_operations() {
    let operand = cube(1., [0.; 3]);
    for op in [
        Operation::Boolean {
            kind: BooleanKind::Difference,
            operand: Box::new(operand.clone()),
        },
        Operation::BooleanSolid {
            kind: BooleanKind::Difference,
            operand: Box::new(operand),
            operand_roles: Default::default(),
        },
    ] {
        assert_eq!(
            serde_json::from_value::<Operation>(serde_json::to_value(&op).unwrap()).unwrap(),
            op
        );
        assert_eq!(
            serde_json::from_str::<Operation>(&serde_json::to_string(&op).unwrap()).unwrap(),
            op
        );
    }
}
