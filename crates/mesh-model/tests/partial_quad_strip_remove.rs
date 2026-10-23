use mesh_model::{
    partial_quad_strip_remove::*, quad_junction::QuadJunctionTopology,
    quad_patch_replace::QuadPatchReplaceParams, *,
};

fn grid(attached: bool) -> PolyMesh {
    let mut text = String::new();
    for y in 0..5 {
        for x in 0..6 {
            text.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for y in 0..4 {
        for x in 0..5 {
            let a = y * 6 + x + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 7, a + 6));
        }
    }
    if attached {
        text.push_str("v 6 0 0\nv 6 1 0\nf 6 31 32 12\n");
    }
    let mut mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for (&id, f) in &mut mesh.faces {
        f.material = 7;
        f.shading = FaceShading::Smooth;
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| [mesh.vertices[v][0] / 6., mesh.vertices[v][1] / 4.])
            .collect();
        mesh.game_attributes.uv1.insert(
            id,
            f.corner_uvs.iter().map(|p| p.map(|x| x * 0.5)).collect(),
        );
        mesh.game_attributes.colors.insert(
            id,
            f.corner_uvs
                .iter()
                .map(|p| [p[0], p[1], 0.25, 1.])
                .collect(),
        );
    }
    mesh
}
fn empty_params() -> Params {
    Params {
        row: (1..5).map(|x| [x as f32, 2., 0.]).collect(),
        patch: QuadPatchReplaceParams {
            boundary_anchor: [0., 0., 0.],
            anchor_tolerance: 0.0001,
            interior_points: vec![],
            topology: QuadJunctionTopology::Authored {
                quads: vec![[0, 1, 2, 3], [0, 1, 2, 3]],
            },
            max_distance: 0.1,
            reference: None,
        },
        end_transitions: [vec![0], vec![1]],
    }
}
#[test]
fn rejects_missing_boundary_branching_and_ambiguous_row_anchors() {
    let source = grid(false);
    let faces = source.faces.keys().copied().collect::<Vec<_>>();
    for row in [
        vec![[1., 2., 0.]; 4],
        vec![[0., 2., 0.], [1., 2., 0.], [2., 2., 0.], [3., 2., 0.]],
        vec![[1., 2., 0.], [3., 2., 0.], [2., 2., 0.], [4., 2., 0.]],
        vec![[1., 2., 0.], [2., 2., 0.], [3., 2., 0.], [4., 2., 1.]],
    ] {
        let mut p = empty_params();
        p.row = row;
        assert!(build(&source, &faces, &p).is_err());
    }
    let mut p = empty_params();
    p.patch.anchor_tolerance = 1.1;
    assert!(
        build(&source, &faces, &p)
            .unwrap_err()
            .to_string()
            .contains("uniquely")
    );
}
fn params() -> Params {
    serde_json::from_str(include_str!(
        "../../../docs/examples/partial-strip-params.json"
    ))
    .unwrap()
}
#[test]
fn removes_open_row_with_two_complete_quad_transitions_and_exact_outside_boundary() {
    let mut source = grid(true);
    let protected = *source
        .edges
        .iter()
        .find(|(_, e)| e.vertices.iter().all(|v| source.vertices[v][1] == 0.))
        .unwrap()
        .0;
    source.edges.get_mut(&protected).unwrap().seam = true;
    source.edges.get_mut(&protected).unwrap().crease = 0.5;
    let faces = source.faces.keys().copied().take(20).collect::<Vec<_>>();
    let p = build(&source, &faces, &params()).unwrap();
    let result = evaluate_reference(&p).unwrap();
    assert_eq!(result.faces.len(), 19);
    assert!(result.faces.values().all(|f| f.vertices.len() == 4));
    assert_eq!(p.output_roles["core"].len(), 1);
    assert_eq!(p.output_roles["transition_start"].len(), 10);
    assert_eq!(p.output_roles["transition_end"].len(), 7);
    let outside = *source.faces.keys().last().unwrap();
    assert_eq!(result.faces[&outside], source.faces[&outside]);
    for id in &p.vertex_roles["boundary"] {
        assert_eq!(result.vertices[id], source.vertices[id]);
    }
    for (id, e) in &source.edges {
        if p.vertex_roles["boundary"].contains(&e.vertices[0])
            && p.vertex_roles["boundary"].contains(&e.vertices[1])
        {
            assert_eq!(result.edges.get(id), Some(e));
        }
    }
    for (id, position) in &source.vertices {
        if position[1] == 2. && (1. ..=4.).contains(&position[0]) {
            assert!(!result.vertices.contains_key(id));
        }
    }
    for id in &p.output_roles["patch"] {
        let face = &result.faces[id];
        for (i, v) in face.vertices.iter().enumerate() {
            if p.vertex_roles["boundary"].contains(v) {
                let parent = source
                    .faces
                    .values()
                    .find(|f| f.vertices.contains(v))
                    .unwrap();
                let j = parent.vertices.iter().position(|w| w == v).unwrap();
                assert_eq!(face.corner_uvs[i], parent.corner_uvs[j]);
            }
        }
    }
    for id in &p.output_roles["patch"] {
        assert_eq!(result.faces[id].material, 7);
        assert_eq!(result.faces[id].shading, FaceShading::Smooth);
        assert!(result.game_attributes.uv1.contains_key(id));
        assert!(result.game_attributes.colors.contains_key(id));
    }
}
#[test]
fn rejects_illegal_transition_attachments_disconnected_groups_and_protected_fields() {
    let source = grid(false);
    let faces = source.faces.keys().copied().collect::<Vec<_>>();
    let mut p = params();
    p.end_transitions.swap(0, 1);
    assert!(
        build(&source, &faces, &p)
            .unwrap_err()
            .to_string()
            .contains("own core end")
    );
    let mut p = params();
    let moved = p.end_transitions[1].pop().unwrap();
    p.end_transitions[0].push(moved);
    assert!(build(&source, &faces, &p).is_err());
    let mut p = params();
    p.end_transitions[1].push(17);
    assert!(build(&source, &faces, &p).is_err());
    let mut protected = source.clone();
    let id = *protected
        .edges
        .iter()
        .find(|(_, e)| {
            e.vertices.iter().all(|v| {
                let p = source.vertices[v];
                p[1] == 2. && p[0] >= 1. && p[0] <= 4.
            })
        })
        .unwrap()
        .0;
    protected.edges.get_mut(&id).unwrap().seam = true;
    assert!(build(&protected, &faces, &params()).is_err());
    let mut protected = source.clone();
    protected.faces.get_mut(&faces[0]).unwrap().material = 99;
    assert!(build(&protected, &faces, &params()).is_err());
    let mut protected = source.clone();
    protected.faces.get_mut(&faces[6]).unwrap().corner_uvs[0][0] += 0.01;
    assert!(build(&protected, &faces, &params()).is_err());
}
#[test]
fn rejects_surface_error_that_exceeds_the_whole_patch_certificate() {
    let mut source = grid(false);
    let faces = source.faces.keys().copied().collect::<Vec<_>>();
    for p in source.vertices.values_mut() {
        p[2] = 0.2 * (p[1] - 2.).powi(2);
    }
    let mut controls = params();
    controls.patch.max_distance = 0.01;
    controls.patch.boundary_anchor[2] = 0.8;
    for p in &mut controls.patch.interior_points {
        p[2] = 0.2 * (p[1] - 2.).powi(2);
    }
    let failure = build(&source, &faces, &controls).unwrap_err().to_string();
    assert!(
        failure.contains("max_distance") || failure.contains("distance audit"),
        "{failure}"
    );
}
