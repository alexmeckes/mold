use mesh_model::*;
fn profile(x: f32) -> Profile {
    Profile {
        outer: ProfileShape::Rectangle {
            center: [x, 0.],
            size: [6., 6.],
        },
        holes: vec![ProfileHole {
            name: "bore".into(),
            shape: ProfileShape::Rectangle {
                center: [x, 0.],
                size: [2., 2.],
            },
        }],
    }
}
fn source() -> PolyMesh {
    let mut m = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Profile {
                profile: profile(0.),
            }),
        )
        .unwrap(),
    )
    .unwrap();
    let face = *m.faces.keys().next().unwrap();
    let n = m.faces[&face].vertices.len();
    m.game_attributes
        .uv1
        .insert(face, (0..n).map(|i| [i as f32 / 16., 0.125]).collect());
    m.game_attributes.colors.insert(
        face,
        (0..n).map(|i| [i as f32 / 16., 0.25, 0.75, 1.]).collect(),
    );
    m.faces.get_mut(&face).unwrap().material = 17;
    m
}
#[test]
fn caps_reverse_each_authored_ring_and_walls_sample_endpoints() {
    let mut m = source();
    for (index, edge) in m.edges.values_mut().enumerate() {
        edge.crease = if index % 2 == 0 { 0.25 } else { 0.75 };
        edge.seam = index % 2 != 0;
    }
    let face = *m.faces.keys().next().unwrap();
    let sf = &m.faces[&face];
    let p = plan(&m, &Operation::ExtrudeProfile { face, height: 0.5 }).unwrap();
    let result = evaluate_reference(&p).unwrap();
    let top = p.output_roles["top"][0];
    assert_eq!(
        result.game_attributes.uv1[&top],
        m.game_attributes.uv1[&face]
    );
    assert_eq!(
        result.game_attributes.colors[&top],
        m.game_attributes.colors[&face]
    );
    let mut expected_uv1 = m.game_attributes.uv1[&face].clone();
    let mut expected_colors = m.game_attributes.colors[&face].clone();
    for range in sf.ring_ranges().unwrap() {
        expected_uv1[range.clone()].reverse();
        expected_colors[range.clone()].reverse();
        for k in range.clone() {
            let j = if k + 1 == range.end {
                range.start
            } else {
                k + 1
            };
            let (&wall, _) = result
                .faces
                .iter()
                .find(|(id, f)| {
                    **id != face
                        && **id != top
                        && f.vertices[0] == sf.vertices[k]
                        && f.vertices[1] == sf.vertices[j]
                })
                .unwrap();
            assert_eq!(
                result.game_attributes.uv1[&wall],
                [k, j, j, k].map(|i| m.game_attributes.uv1[&face][i])
            );
            assert_eq!(
                result.game_attributes.colors[&wall],
                [k, j, j, k].map(|i| m.game_attributes.colors[&face][i])
            );
        }
    }
    assert_eq!(result.game_attributes.uv1[&face], expected_uv1);
    assert_eq!(result.game_attributes.colors[&face], expected_colors);
    assert!(result.faces.values().all(|f| f.material == 17));
    // Compare endpoint UV0s in a common vertex order across each shared edge.
    // This expectation comes from the actual charts, independently of planner roles.
    let mut discontinuities = 0;
    for edge in result.edges.values() {
        let endpoints = edge.vertices;
        let charts = result
            .faces
            .values()
            .filter_map(|f| {
                let a = f.vertices.iter().position(|v| *v == endpoints[0])?;
                let b = f.vertices.iter().position(|v| *v == endpoints[1])?;
                Some([f.corner_uvs[a], f.corner_uvs[b]])
            })
            .collect::<Vec<_>>();
        if charts.len() == 2 && charts[0] != charts[1] {
            discontinuities += 1;
            assert!(edge.seam, "UV0 discontinuity must be marked as seam");
        }
    }
    assert!(discontinuities > 0);
    for (&id, old) in &m.edges {
        assert_eq!(result.edges[&id].crease, old.crease);
        let points = old.vertices.map(|v| m.vertices[&v]);
        let top_edge = result
            .edges
            .values()
            .find(|edge| {
                let p = edge.vertices.map(|v| result.vertices[&v]);
                p.iter().all(|q| q[2] == 0.5)
                    && ((p[0][..2] == points[0][..2] && p[1][..2] == points[1][..2])
                        || (p[0][..2] == points[1][..2] && p[1][..2] == points[0][..2]))
            })
            .unwrap();
        assert_eq!(top_edge.crease, old.crease);
        if old.seam {
            assert!(result.edges[&id].seam);
            assert!(top_edge.seam);
        }
    }
}
#[test]
fn sequential_disjoint_extrusions_preserve_first_solid_exactly() {
    let m = source();
    let first_face = *m.faces.keys().next().unwrap();
    let append = plan(
        &m,
        &Operation::AppendProfile {
            profile: profile(12.),
        },
    )
    .unwrap();
    let second_face = append.output_roles["faces"][0];
    let mut m = evaluate_reference(&append).unwrap();
    let n = m.faces[&second_face].vertices.len();
    m.game_attributes
        .uv1
        .insert(second_face, vec![[0.1, 0.7]; n]);
    m.game_attributes
        .colors
        .insert(second_face, vec![[0.2, 0.4, 0.6, 1.]; n]);
    let mut first = evaluate_reference(
        &plan(
            &m,
            &Operation::ExtrudeProfile {
                face: first_face,
                height: 0.5,
            },
        )
        .unwrap(),
    )
    .unwrap();
    // Deliberately authored metadata on the completed first solid must survive
    // the next extrusion even where its UV0 charts would suggest a seam.
    for (index, edge) in first.edges.values_mut().enumerate() {
        if !edge
            .vertices
            .iter()
            .any(|v| first.faces[&second_face].vertices.contains(v))
        {
            edge.seam = index % 2 != 0;
            edge.crease = 0.375;
        }
    }
    let second = evaluate_reference(
        &plan(
            &first,
            &Operation::ExtrudeProfile {
                face: second_face,
                height: 0.75,
            },
        )
        .unwrap(),
    )
    .unwrap();
    for (&id, f) in &first.faces {
        if id == second_face {
            continue;
        }
        assert_eq!(&second.faces[&id], f);
        assert_eq!(
            second.game_attributes.uv1.get(&id),
            first.game_attributes.uv1.get(&id)
        );
        assert_eq!(
            second.game_attributes.colors.get(&id),
            first.game_attributes.colors.get(&id)
        );
    }
    for (&id, p) in &first.vertices {
        assert_eq!(&second.vertices[&id], p);
    }
    for (&id, e) in &first.edges {
        if !e
            .vertices
            .iter()
            .any(|v| first.faces[&second_face].vertices.contains(v))
        {
            assert_eq!(&second.edges[&id], e);
        }
    }
}
