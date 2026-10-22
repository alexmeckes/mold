use mesh_model::{
    profile::{Profile, ProfileHole, ProfileShape},
    *,
};
fn apply(m: &PolyMesh, op: Operation) -> PolyMesh {
    evaluate_reference(&plan(m, &op).unwrap()).unwrap()
}
fn profile(x: f32) -> Profile {
    Profile {
        outer: ProfileShape::Rectangle {
            center: [x, 0.],
            size: [2., 2.],
        },
        holes: vec![ProfileHole {
            name: "bore".into(),
            shape: ProfileShape::Rectangle {
                center: [x, 0.],
                size: [0.5, 0.5],
            },
        }],
    }
}
fn source() -> PolyMesh {
    let mut m = apply(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [2.; 3] }),
    );
    for (&id, f) in &mut m.faces {
        f.material = 7;
        m.game_attributes.uv1.insert(id, f.corner_uvs.clone());
        m.game_attributes
            .colors
            .insert(id, vec![[0.1, 0.3, 0.5, 1.]; f.vertices.len()]);
    }
    for e in m.edges.values_mut() {
        e.seam = true;
        e.crease = 0.5;
    }
    m
}
#[test]
fn append_preserves_attributed_existing_component_and_exposes_only_new_faces() {
    let m = source();
    let p = plan(
        &m,
        &Operation::AppendProfile {
            profile: profile(4.),
        },
    )
    .unwrap();
    let ids = &p.output_roles["faces"];
    assert_eq!(ids.len(), 1);
    assert!(!m.faces.contains_key(&ids[0]));
    let q = evaluate_reference(&p).unwrap();
    for (id, f) in &m.faces {
        assert_eq!(&q.faces[id], f);
    }
    for (id, v) in &m.vertices {
        assert_eq!(&q.vertices[id], v);
    }
    for (id, e) in &m.edges {
        assert_eq!(&q.edges[id], e);
    }
    assert_eq!(q.game_attributes, m.game_attributes);
    assert!(ids[0].0 >= m.next_id);
    assert!(q.next_id > m.next_id);
    assert_eq!(q.faces[&ids[0]].hole_names, ["bore"]);
    let offset = apply(
        &q,
        Operation::ProfileOffsetMiter {
            face: ids[0],
            distance: 0.125,
        },
    );
    assert_eq!(offset.game_attributes, m.game_attributes);
    for (id, v) in &m.vertices {
        assert_eq!(&offset.vertices[id], v);
    }
    assert!(
        plan(
            &m,
            &Operation::Primitive(Primitive::Profile {
                profile: profile(4.)
            })
        )
        .is_err()
    );
}
#[test]
fn append_collision_and_invalid_profile_reject_without_mutating_source() {
    let m = source();
    let before = m.clone();
    assert!(matches!(
        plan(
            &m,
            &Operation::AppendProfile {
                profile: profile(0.75)
            }
        ),
        Err(ModelError::Intersection { .. })
    ));
    let mut bad = profile(4.);
    bad.holes[0].name = String::new();
    assert!(plan(&m, &Operation::AppendProfile { profile: bad }).is_err());
    assert_eq!(m, before);
    let empty = apply(
        &PolyMesh::default(),
        Operation::AppendProfile {
            profile: profile(4.),
        },
    );
    assert_eq!(empty.faces.len(), 1);
    validate(&empty).unwrap();
}
