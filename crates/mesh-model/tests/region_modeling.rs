use mesh_model::{
    game::{self, Edit, GameOperation, RegionCap},
    *,
};
fn eval(m: &PolyMesh, op: Operation) -> PolyMesh {
    evaluate_reference(&plan(m, &op).unwrap()).unwrap()
}
fn cube() -> PolyMesh {
    eval(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [2.; 3] }),
    )
}
fn author(m: &mut PolyMesh) {
    for (&id, f) in &mut m.faces {
        f.material = id.0 as u32;
        m.game_attributes.uv1.insert(
            id,
            (0..f.vertices.len())
                .map(|i| [i as f32, id.0 as f32])
                .collect(),
        );
        m.game_attributes.colors.insert(
            id,
            (0..f.vertices.len())
                .map(|i| [i as f32 / f.vertices.len() as f32, 0.2, 0.3, 1.])
                .collect(),
        );
    }
    for e in m.edges.values_mut() {
        e.seam = true;
        e.crease = 0.5;
    }
}
fn edit(m: &PolyMesh, faces: Vec<FaceId>, edit: Edit) -> OperationPlan {
    plan(m, &Operation::Game(GameOperation::Edit { faces, edit })).unwrap()
}
fn top(m: &PolyMesh) -> FaceId {
    *m.faces
        .iter()
        .find(|(_, f)| f.vertices.iter().all(|v| m.vertices[v][2] > 0.9))
        .unwrap()
        .0
}
#[test]
fn extraction_duplicate_and_separate_preserve_all_channels_and_provenance() {
    let mut m = cube();
    author(&mut m);
    let face = top(&m);
    let extracted = game::extract(&m, &[face], RegionCap::Open).unwrap();
    assert_eq!(extracted.faces.len(), 1);
    assert_eq!(extracted.faces[&face], m.faces[&face]);
    assert_eq!(
        extracted.game_attributes.uv1[&face],
        m.game_attributes.uv1[&face]
    );
    assert!(extracted.edges.values().all(|e| e.seam && e.crease == 0.5));
    for separate in [false, true] {
        let e = if separate {
            Edit::SeparateRegion {
                offset: [0., 0., 2.],
                cap: RegionCap::Open,
            }
        } else {
            Edit::DuplicateRegion {
                offset: [0., 0., 2.],
                cap: RegionCap::Open,
            }
        };
        let p = edit(&m, vec![face], e);
        let out = evaluate_reference(&p).unwrap();
        validate(&out).unwrap();
        let child = p.output_roles["faces"][0];
        assert_eq!(p.provenance[&child], vec![face]);
        assert_eq!(
            out.game_attributes.uv1[&child],
            m.game_attributes.uv1[&face]
        );
        assert_eq!(
            out.game_attributes.colors[&child],
            m.game_attributes.colors[&face]
        );
        assert_eq!(out.faces[&child].corner_uvs, m.faces[&face].corner_uvs);
        assert_eq!(out.faces[&child].material, m.faces[&face].material);
        assert_eq!(out.faces.contains_key(&face), !separate);
        for (&v, &old) in out.faces[&child]
            .vertices
            .iter()
            .zip(&m.faces[&face].vertices)
        {
            assert_eq!(
                out.vertices[&v],
                [
                    m.vertices[&old][0],
                    m.vertices[&old][1],
                    m.vertices[&old][2] + 2.
                ]
            );
        }
        assert!(
            out.edges
                .values()
                .filter(|e| e
                    .vertices
                    .iter()
                    .all(|v| out.faces[&child].vertices.contains(v)))
                .all(|e| e.seam && e.crease == 0.5)
        );
    }
    let before = m.clone();
    assert!(
        plan(
            &m,
            &Operation::Game(GameOperation::Edit {
                faces: vec![face],
                edit: Edit::SeparateRegion {
                    offset: [0.; 3],
                    cap: RegionCap::Open
                }
            })
        )
        .is_err()
    );
    assert_eq!(m, before);
}
#[test]
fn plane_cut_conforms_neighbors_and_interpolates_each_chart() {
    let mut m = cube();
    author(&mut m);
    let face = top(&m);
    let p = edit(
        &m,
        vec![face],
        Edit::CutRegion {
            origin: [0.; 3],
            normal: [1., 0., 0.],
        },
    );
    let out = evaluate_reference(&p).unwrap();
    validate(&out).unwrap();
    assert_eq!(out.faces.len(), m.faces.len() + 1);
    assert_eq!(p.output_roles["conformed"].len(), 2);
    for &id in &p.output_roles["faces"] {
        assert_eq!(p.provenance[&id], vec![face]);
        assert_eq!(out.faces[&id].material, m.faces[&face].material);
    }
    let created = out
        .vertices
        .keys()
        .filter(|id| !m.vertices.contains_key(id))
        .copied()
        .collect::<Vec<_>>();
    assert_eq!(created.len(), 2);
    for v in created {
        assert_eq!(out.vertices[&v][0], 0.);
        let incident = out
            .faces
            .iter()
            .filter(|(_, f)| f.vertices.contains(&v))
            .collect::<Vec<_>>();
        assert_eq!(incident.len(), 3);
        for (&id, f) in incident {
            let i = f.vertices.iter().position(|x| *x == v).unwrap();
            let parent = p.provenance[&id][0];
            assert_eq!(out.game_attributes.uv1[&id][i][1], parent.0 as f32);
            assert!((out.game_attributes.uv1[&id][i][0] * 2.).fract() == 0.);
        }
    }
    assert_eq!(
        out.edges
            .values()
            .filter(|e| e.seam && e.crease == 0.5)
            .count(),
        m.edges.len() + 2
    );
}
#[test]
fn corner_connection_and_atomic_invalid_cuts() {
    let mut m = cube();
    author(&mut m);
    let face = top(&m);
    let p = edit(
        &m,
        vec![face],
        Edit::ConnectCorners {
            first: 0,
            second: 2,
        },
    );
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(p.output_roles["connected"].len(), 2);
    assert_eq!(out.vertices, m.vertices);
    assert_eq!(out.faces.len(), 7);
    assert!(
        p.output_roles["connected"]
            .iter()
            .all(|id| out.faces[id].vertices.len() == 3)
    );
    for e in [
        Edit::ConnectCorners {
            first: 0,
            second: 1,
        },
        Edit::ConnectCorners {
            first: 0,
            second: 9,
        },
        Edit::CutRegion {
            origin: [5., 0., 0.],
            normal: [1., 0., 0.],
        },
        Edit::CutRegion {
            origin: [0.; 3],
            normal: [0.; 3],
        },
    ] {
        let before = m.clone();
        assert!(
            plan(
                &m,
                &Operation::Game(GameOperation::Edit {
                    faces: vec![face],
                    edit: e
                })
            )
            .is_err()
        );
        assert_eq!(m, before);
    }
}

#[test]
fn regional_cut_tolerance_uses_selection_and_rejects_near_plane_features() {
    let mut m = eval(
        &PolyMesh::default(),
        Operation::Game(GameOperation::Create {
            surface: game::Surface::Grid {
                size: [2.; 2],
                divisions: [2, 1],
            },
            origin: [0.; 3],
            material: 0,
        }),
    );
    let selected = *m
        .faces
        .iter()
        .find(|(_, f)| f.vertices.iter().all(|v| m.vertices[v][0] >= 0.))
        .unwrap()
        .0;
    let mut distant = eval(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [1e6; 3] }),
    );
    for p in distant.vertices.values_mut() {
        p[2] += 2e6;
    }
    let shift = m.next_id;
    for (id, p) in &distant.vertices {
        m.vertices.insert(VertexId(id.0 + shift), *p);
    }
    for (id, f) in &distant.faces {
        let mut f = f.clone();
        for v in &mut f.vertices {
            v.0 += shift;
        }
        m.faces.insert(FaceId(id.0 + shift), f);
    }
    for (id, e) in &distant.edges {
        let mut e = e.clone();
        for v in &mut e.vertices {
            v.0 += shift;
        }
        m.edges.insert(EdgeId(id.0 + shift), e);
    }
    m.next_id = shift + distant.next_id;
    validate(&m).unwrap();
    let p = edit(
        &m,
        vec![selected],
        Edit::CutRegion {
            origin: [0.005, 0., 0.],
            normal: [1., 0., 0.],
        },
    );
    let out = evaluate_reference(&p).unwrap();
    assert!(
        out.vertices
            .values()
            .any(|v| (v[0] - 0.005).abs() < 1e-6 && v[2] == 0.)
    );
    let m = cube();
    assert!(
        plan(
            &m,
            &Operation::Game(GameOperation::Edit {
                faces: vec![top(&m)],
                edit: Edit::CutRegion {
                    origin: [1. - 5e-8, 0., 0.],
                    normal: [1., 0., 0.]
                }
            })
        )
        .is_err()
    );
}
