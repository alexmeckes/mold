use mesh_model::{
    game::{GameOperation, HeightfieldDiagonal, Surface},
    *,
};
fn operation(diagonal: HeightfieldDiagonal, base: Option<f32>) -> Operation {
    Operation::Game(GameOperation::Create {
        surface: Surface::Heightfield {
            size: [2., 3.],
            divisions: [1, 1],
            heights: vec![0., 0., 0., 3.],
            diagonal,
            base,
        },
        origin: [2., -1., 4.],
        material: 7,
    })
}
fn volume(m: &PolyMesh) -> f64 {
    let t = triangulate(m).unwrap().mesh;
    t.triangles
        .iter()
        .map(|v| {
            let [a, b, c] = v.map(|i| t.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
#[test]
fn diagonals_have_independent_analytic_volumes_and_semantic_roles() {
    for (diagonal, expected) in [
        (HeightfieldDiagonal::SouthwestNortheast, 12.),
        (HeightfieldDiagonal::SoutheastNorthwest, 9.),
    ] {
        let p = plan(&PolyMesh::default(), &operation(diagonal, Some(-1.))).unwrap();
        let m = evaluate_reference(&p).unwrap();
        assert!((volume(&m) - expected).abs() < 1e-10);
        assert_eq!(p.output_roles["top"].len(), 2);
        assert_eq!(p.output_roles["side"].len(), 4);
        assert_eq!(p.output_roles["bottom"].len(), 2);
        assert_eq!(p.vertex_roles["border"].len(), 4);
        assert_eq!(p.edge_roles["border"].len(), 4);
        assert!(p.edge_roles["boundary"].is_empty());
        assert_eq!(m.vertices.len(), 8);
        assert!(m.faces.values().all(|f| f.material == 7));
        assert_eq!(
            m,
            evaluate_reference(
                &plan(&PolyMesh::default(), &operation(diagonal, Some(-1.))).unwrap()
            )
            .unwrap()
        );
    }
}
#[test]
fn open_sheet_and_attributes_are_preserved_when_appending() {
    let p = plan(
        &PolyMesh::default(),
        &operation(HeightfieldDiagonal::SouthwestNortheast, None),
    )
    .unwrap();
    assert_eq!(p.edge_roles["boundary"].len(), 4);
    assert!(p.output_roles["bottom"].is_empty());
    let mut source = evaluate_reference(&p).unwrap();
    for (&id, f) in &source.faces {
        source
            .game_attributes
            .colors
            .insert(id, vec![[0.2, 0.4, 0.6, 1.]; f.vertices.len()]);
    }
    let mut append = operation(HeightfieldDiagonal::SoutheastNorthwest, Some(-1.));
    let Operation::Game(GameOperation::Create { origin, .. }) = &mut append else {
        unreachable!()
    };
    *origin = [20., -1., 4.];
    let p = plan(&source, &append).unwrap();
    let result = evaluate_reference(&p).unwrap();
    assert_eq!(source.game_attributes, result.game_attributes);
    for (id, face) in &source.faces {
        assert_eq!(result.faces[id], *face);
    }
    for (id, point) in &source.vertices {
        assert_eq!(result.vertices[id], *point);
    }
}
#[test]
fn invalid_height_count_base_and_sampling_are_rejected_without_source_changes() {
    let source = PolyMesh::default();
    for surface in [
        Surface::Heightfield {
            size: [2., 2.],
            divisions: [1, 1],
            heights: vec![0.; 3],
            diagonal: HeightfieldDiagonal::SouthwestNortheast,
            base: None,
        },
        Surface::Heightfield {
            size: [2., 2.],
            divisions: [1, 1],
            heights: vec![0.; 4],
            diagonal: HeightfieldDiagonal::SouthwestNortheast,
            base: Some(0.),
        },
        Surface::Heightfield {
            size: [2., 2.],
            divisions: [33, 1],
            heights: vec![],
            diagonal: HeightfieldDiagonal::SouthwestNortheast,
            base: None,
        },
    ] {
        assert!(
            plan(
                &source,
                &Operation::Game(GameOperation::Create {
                    surface,
                    origin: [0.; 3],
                    material: 0
                })
            )
            .is_err()
        );
        assert_eq!(source, PolyMesh::default());
    }
}
#[test]
fn asymmetric_sampling_retains_row_major_heights_origin_and_uvs() {
    let p = plan(
        &PolyMesh::default(),
        &Operation::Game(GameOperation::Create {
            surface: Surface::Heightfield {
                size: [4., 2.],
                divisions: [2, 1],
                heights: vec![0., 1., 2., 3., 4., 5.],
                diagonal: HeightfieldDiagonal::SouthwestNortheast,
                base: None,
            },
            origin: [10., 20., 30.],
            material: 3,
        }),
    )
    .unwrap();
    let m = evaluate_reference(&p).unwrap();
    let expected = [
        [8., 19., 30.],
        [10., 19., 31.],
        [12., 19., 32.],
        [8., 21., 33.],
        [10., 21., 34.],
        [12., 21., 35.],
    ];
    for (&id, point) in p.vertex_roles["top"].iter().zip(expected) {
        assert_eq!(m.vertices[&id], point);
    }
    for &id in &p.output_roles["top"] {
        let f = &m.faces[&id];
        for (&v, &uv) in f.vertices.iter().zip(&f.corner_uvs) {
            let q = m.vertices[&v];
            assert_eq!(uv, [(q[0] - 8.) / 4., (q[1] - 19.) / 2.]);
        }
    }
    assert_eq!(p.edge_roles["south"].len(), 2);
    assert_eq!(p.edge_roles["north"].len(), 2);
    assert_eq!(p.edge_roles["west"].len(), 1);
    assert_eq!(p.edge_roles["east"].len(), 1);
}
