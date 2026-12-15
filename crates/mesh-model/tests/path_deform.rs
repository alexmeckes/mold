use mesh_model::{path_deform::*, *};
fn cube() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn params() -> PathDeformParams {
    PathDeformParams {
        path: vec![[0.; 3], [4., 0., 0.]],
        anchor: [0.; 3],
        source_forward: [1., 0., 0.],
        source_up: [0., 0., 1.],
        target_up: [0., 0., 1.],
        source_domain: [-1., 1.],
        length_policy: PathLengthPolicy::Stretch,
    }
}
fn apply(m: &PolyMesh, p: PathDeformParams) -> Result<OperationPlan, ModelError> {
    plan(
        m,
        &Operation::PathDeform {
            faces: m.faces.keys().copied().collect(),
            params: p,
        },
    )
}
#[test]
fn straight_stretch_preserves_topology_and_fields() {
    let mut m = cube();
    for (&id, f) in &mut m.faces {
        f.material = 7;
        m.game_attributes.uv1.insert(id, f.corner_uvs.clone());
        m.game_attributes
            .colors
            .insert(id, vec![[0.2, 0.3, 0.4, 1.]; f.vertices.len()]);
    }
    for e in m.edges.values_mut() {
        e.seam = true;
        e.crease = 0.5;
    }
    let p = apply(&m, params()).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(out.faces, m.faces);
    assert_eq!(out.edges, m.edges);
    assert_eq!(out.game_attributes, m.game_attributes);
    assert_eq!(out.next_id, m.next_id);
    for (&id, point) in &m.vertices {
        assert_eq!(
            out.vertices[&id],
            [2. * (point[0] + 1.), point[1], point[2]]
        );
    }
    assert_eq!(p.output_roles["target"].len(), 6);
    assert_eq!(p.vertex_roles["target"].len(), 8);
    assert_eq!(p.edge_roles["target"].len(), 12);
}
#[test]
fn preserve_distance_uses_only_source_length() {
    let m = cube();
    let mut p = params();
    p.length_policy = PathLengthPolicy::PreserveDistance;
    let out = evaluate_reference(&apply(&m, p).unwrap()).unwrap();
    for (&id, point) in &m.vertices {
        assert_eq!(out.vertices[&id], [point[0] + 1., point[1], point[2]]);
    }
}
#[test]
fn domain_frame_incomplete_component_and_fold_reject() {
    let m = cube();
    let mut p = params();
    p.source_domain = [-0.9, 1.];
    assert!(apply(&m, p).is_err());
    let mut p = params();
    p.source_up = p.source_forward;
    assert!(apply(&m, p).is_err());
    let mut p = params();
    p.target_up = [1., 0., 0.];
    assert!(apply(&m, p).is_err());
    let mut p = params();
    p.length_policy = PathLengthPolicy::PreserveDistance;
    p.path = vec![[0.; 3], [1., 0., 0.]];
    assert!(apply(&m, p).is_err());
    assert!(
        plan(
            &m,
            &Operation::PathDeform {
                faces: vec![*m.faces.keys().next().unwrap()],
                params: params()
            }
        )
        .is_err()
    );
    let mut p = params();
    p.path = vec![[0.; 3], [1., 0., 0.], [1., 1., 0.], [0., 1., 0.]];
    assert!(apply(&m, p).is_err());
}
#[test]
fn sampled_quarter_arc_matches_independent_endpoint_frames() {
    // A small triangular sheet spans a sampled quarter-circle's endpoints.
    // No automatic triangulation or frame interpolation is implied.
    let m = mesh_model::obj::import_obj(
        "v 0 0 0\nv 1 0 0\nv 0 0 0.1\nf 1 2 3\n",
        &Default::default(),
        1,
    )
    .unwrap()
    .mesh;
    let mut p = params();
    p.source_domain = [0., 1.];
    p.path = vec![
        [1., 0., 0.],
        [2f64.sqrt() / 2., 2f64.sqrt() / 2., 0.],
        [0., 1., 0.],
    ];
    let out = evaluate_reference(&apply(&m, p).unwrap()).unwrap();
    for (&id, point) in &m.vertices {
        let expected = if point[0] == 1. {
            [0., 1., point[2]]
        } else {
            [1., 0., point[2]]
        };
        assert_eq!(out.vertices[&id], expected);
    }
}
#[test]
fn diagonal_endpoints_and_extreme_domain() {
    let m = mesh_model::obj::import_obj(
        "v 0 0 0\nv 1 0 0\nv 0 0 0.1\nf 1 2 3\n",
        &Default::default(),
        1,
    )
    .unwrap()
    .mesh;
    let mut p = params();
    p.source_domain = [0., 1.];
    p.path = vec![[0.; 3], [0.7, 0.9, 1.1], [1.7, 2.3, 3.1]];
    let out = evaluate_reference(&apply(&m, p.clone()).unwrap()).unwrap();
    let endpoint = m.vertices.iter().find(|(_, v)| v[0] == 1.).unwrap().0;
    assert_eq!(out.vertices[endpoint], [1.7, 2.3, 3.1]);
    p.source_domain = [-f64::MAX, f64::MAX];
    assert!(apply(&m, p).is_err());
}
#[test]
fn owned_open_holed_sweep_preserves_unrelated_geometry() {
    let mut source = cube();
    for (&id, face) in &source.faces {
        source
            .game_attributes
            .uv1
            .insert(id, face.corner_uvs.clone());
        source
            .game_attributes
            .colors
            .insert(id, vec![[0.2, 0.4, 0.6, 1.]; face.vertices.len()]);
    }
    for edge in source.edges.values_mut() {
        edge.seam = true;
        edge.crease = 0.75;
    }
    let profile = Profile {
        outer: profile::ProfileShape::Rectangle {
            center: [0.; 2],
            size: [0.4, 0.4],
        },
        holes: vec![profile::ProfileHole {
            name: "bore".into(),
            shape: profile::ProfileShape::Rectangle {
                center: [0.; 2],
                size: [0.2, 0.2],
            },
        }],
    };
    let planned = plan(
        &source,
        &Operation::OpenPathSweep {
            station_tangents: None,
            start_tangent: None,
            end_tangent: None,
            profile,
            path: vec![[5., 0., 0.], [5., 0., 2.]],
            initial_up: [1., 0., 0.],
            twist_degrees: 0.,
            material: 8,
        },
    )
    .unwrap();
    let out = evaluate_reference(&planned).unwrap();
    assert!(!planned.output_roles["start_cap"].is_empty());
    assert!(!planned.output_roles["end_cap"].is_empty());
    assert!(!planned.output_roles["hole_walls.bore"].is_empty());
    for (&id, f) in &source.faces {
        assert_eq!(&out.faces[&id], f);
    }
    for (&id, v) in &source.vertices {
        assert_eq!(&out.vertices[&id], v);
    }
    for (&id, e) in &source.edges {
        assert_eq!(&out.edges[&id], e);
    }
    for (&id, values) in &source.game_attributes.uv1 {
        assert_eq!(&out.game_attributes.uv1[&id], values);
    }
    for (&id, values) in &source.game_attributes.colors {
        assert_eq!(&out.game_attributes.colors[&id], values);
    }
    for id in &planned.output_roles["faces"] {
        assert_eq!(out.faces[id].material, 8);
    }
}
