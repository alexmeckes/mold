use mesh_model::{game::GameOperation, *};
fn prism() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Cylinder {
                radius: 1.,
                height: 2.,
                segments: 5,
            }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn longitudinal(m: &PolyMesh) -> Vec<EdgeId> {
    m.edges
        .iter()
        .filter(|(_, e)| {
            let a = m.vertices[&e.vertices[0]];
            let b = m.vertices[&e.vertices[1]];
            (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6
        })
        .map(|(&id, _)| id)
        .collect()
}
#[test]
fn adjacent_nonorthogonal_profile_corners_get_multiple_circular_fillets() {
    let mut m = prism();
    for (&id, f) in &m.faces {
        m.game_attributes
            .uv1
            .insert(id, vec![[0.3, 0.7]; f.vertices.len()]);
        m.game_attributes
            .colors
            .insert(id, vec![[0.2, 0.4, 0.6, 1.]; f.vertices.len()]);
    }
    let edges = longitudinal(&m);
    assert_eq!(edges.len(), 5);
    let op = Operation::Game(GameOperation::PrismaticFillet {
        edges,
        width: 0.1,
        segments: 4,
    });
    let p = plan(&m, &op).unwrap();
    let out = evaluate_reference(&p).unwrap();
    validate(&out).unwrap();
    assert_eq!(p.output_roles["fillet"].len(), 20);
    assert_eq!(out.faces.len(), m.faces.len() + 20);
    assert_eq!(out.game_attributes.uv1.len(), out.faces.len());
    assert_eq!(out.game_attributes.colors.len(), out.faces.len());
    assert!(out.game_attributes.colors.values().flatten().all(|c| {
        c.iter()
            .zip([0.2, 0.4, 0.6, 1.])
            .all(|(a, b)| (a - b).abs() < 1e-6)
    }));
    assert!(
        p.output_roles["fillet"]
            .iter()
            .all(|id| !p.provenance[id].is_empty())
    );
}
#[test]
fn invalid_selections_widths_and_angles_are_atomic() {
    let m = prism();
    let edges = longitudinal(&m);
    for (selection, width) in [
        (vec![edges[0]], 0.1),
        (vec![edges[0], edges[0]], 0.1),
        (edges.clone(), 3.),
        (edges.clone(), f32::NAN),
    ] {
        let before = m.clone();
        assert!(
            plan(
                &m,
                &Operation::Game(GameOperation::PrismaticFillet {
                    edges: selection,
                    width,
                    segments: 4
                })
            )
            .is_err()
        );
        assert_eq!(m, before);
    }
}

#[test]
fn fillet_selection_order_does_not_change_result_or_roles() {
    let m = prism();
    let mut edges = longitudinal(&m);
    let run = |edges| {
        let p = plan(
            &m,
            &Operation::Game(GameOperation::PrismaticFillet {
                edges,
                width: 0.1,
                segments: 2,
            }),
        )
        .unwrap();
        (evaluate_reference(&p).unwrap(), p.output_roles)
    };
    let a = run(edges.clone());
    edges.reverse();
    assert_eq!(a, run(edges));
}
