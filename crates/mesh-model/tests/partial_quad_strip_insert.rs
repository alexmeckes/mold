use mesh_model::{
    partial_quad_strip_insert::Params, quad_junction::QuadJunctionTopology,
    quad_patch_replace::QuadPatchReplaceParams, *,
};
fn fixture() -> (PolyMesh, Vec<FaceId>, Params) {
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
    let grid = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    let faces = grid.faces.keys().copied().collect::<Vec<_>>();
    let remove = serde_json::from_str(include_str!(
        "../../../docs/examples/partial-strip-params.json"
    ))
    .unwrap();
    let p = partial_quad_strip_remove::build(&grid, &faces, &remove).unwrap();
    let source = evaluate_reference(&p).unwrap();
    let mut boundary = p.vertex_roles["boundary"].clone();
    // Disk boundary order is the oriented source polygon boundary, not ID order.
    let mut successor = std::collections::BTreeMap::new();
    for f in grid.faces.values() {
        for i in 0..4 {
            let a = f.vertices[i];
            let b = f.vertices[(i + 1) % 4];
            if grid
                .faces
                .values()
                .filter(|f| f.vertices.contains(&a) && f.vertices.contains(&b))
                .count()
                == 1
            {
                successor.insert(a, b);
            }
        }
    }
    let first = *grid
        .vertices
        .iter()
        .find(|(_, p)| **p == [0., 0., 0.])
        .unwrap()
        .0;
    boundary.clear();
    let mut v = first;
    loop {
        boundary.push(v);
        v = successor[&v];
        if v == first {
            break;
        }
    }
    let inside = grid
        .vertices
        .keys()
        .filter(|v| !boundary.contains(v))
        .copied()
        .collect::<Vec<_>>();
    let all = boundary
        .iter()
        .chain(inside.iter())
        .copied()
        .collect::<Vec<_>>();
    let quads = grid
        .faces
        .values()
        .map(|f| {
            std::array::from_fn(|i| all.iter().position(|v| *v == f.vertices[i]).unwrap() as u32)
        })
        .collect();
    let params = Params {
        row: (1..5).map(|x| [x as f32, 2., 0.]).collect(),
        patch: QuadPatchReplaceParams {
            boundary_anchor: [0., 0., 0.],
            anchor_tolerance: 0.0001,
            interior_points: inside.iter().map(|v| grid.vertices[v]).collect(),
            topology: QuadJunctionTopology::Authored { quads },
            max_distance: 0.1,
            reference: None,
        },
        end_transitions: [
            (0..20)
                .filter(|i| i % 5 < 2 || (i % 5 == 2 && (*i < 5 || *i >= 15)))
                .collect(),
            (0..20).filter(|i| i % 5 >= 3).collect(),
        ],
    };
    (source, p.output_roles["patch"].clone(), params)
}
#[test]
fn adds_local_row_and_retains_boundary() {
    let (source, faces, params) = fixture();
    let plan = partial_quad_strip_insert::build(&source, &faces, &params).unwrap();
    let mesh = evaluate_reference(&plan).unwrap();
    assert_eq!(mesh.faces.len(), 20);
    assert_eq!(plan.output_roles["core"].len(), 2);
    assert_eq!(plan.output_roles["transition_start"].len(), 10);
    assert_eq!(plan.output_roles["transition_end"].len(), 8);
    for v in &plan.vertex_roles["boundary"] {
        assert_eq!(mesh.vertices[v], source.vertices[v]);
    }
}
#[test]
fn rejects_non_addition_and_wrong_end_groups() {
    let (source, faces, mut p) = fixture();
    p.end_transitions.swap(0, 1);
    assert!(partial_quad_strip_insert::build(&source, &faces, &p).is_err());
    p.end_transitions.swap(0, 1);
    p.row[1] = p.row[0];
    assert!(partial_quad_strip_insert::build(&source, &faces, &p).is_err());
}

#[test]
fn solved_two_quad_template_adds_real_open_row() {
    let source = obj::import_obj(
        "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nv 0 -1 0\nv 1 -1 0\nf 1 2 3 4\nf 2 1 5 6\n",
        &obj::ImportOptions::default(),
        1,
    )
    .unwrap()
    .mesh;
    let faces = source.faces.keys().copied().collect::<Vec<_>>();
    let params = solved_partial_quad_strip_insert::Params {
        boundary_anchor: [0., 0., 0.],
        anchor_tolerance: 0.0001,
        max_distance: 0.1,
    };
    let plan = solved_partial_quad_strip_insert::build(&source, &faces, &params).unwrap();
    let mesh = evaluate_reference(&plan).unwrap();
    assert_eq!(mesh.faces.len(), 4);
    assert_eq!(mesh.vertices.len(), 8);
    assert_eq!(plan.output_roles["core"].len(), 2);
    assert_eq!(plan.output_roles["transition_start"].len(), 1);
    assert_eq!(plan.output_roles["transition_end"].len(), 1);
    for (id, p) in &source.vertices {
        assert_eq!(mesh.vertices[id], *p);
    }
    assert!(mesh.vertices.values().any(|p| *p == [0.5, 0.25, 0.]));
    assert!(mesh.vertices.values().any(|p| *p == [0.5, -0.25, 0.]));
}
#[test]
fn curved_template_preserves_outside_fields_and_rejects_protection_and_small_error() {
    let mut source=obj::import_obj("v 0 0 0\nv 1 0 0\nv 1 1 0.2\nv 0 1 0.2\nv 0 -1 0.2\nv 1 -1 0.2\nv 2 0 0\nv 2 1 0.2\nf 1 2 3 4\nf 2 1 5 6\nf 2 7 8 3\n",&obj::ImportOptions::default(),1).unwrap().mesh;
    for (&id, f) in &mut source.faces {
        f.material = 7;
        f.shading = FaceShading::Smooth;
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| {
                let p = source.vertices[v];
                [p[0], p[1]]
            })
            .collect();
        source.game_attributes.uv1.insert(id, f.corner_uvs.clone());
        source.game_attributes.colors.insert(
            id,
            f.corner_uvs
                .iter()
                .map(|p| [p[0] / 2., (p[1] + 1.) / 2., 0.25, 1.])
                .collect(),
        );
    }
    let faces = source.faces.keys().take(2).copied().collect::<Vec<_>>();
    let outside = *source.faces.keys().last().unwrap();
    let mut params = solved_partial_quad_strip_insert::Params {
        boundary_anchor: [0., 0., 0.],
        anchor_tolerance: 0.0001,
        max_distance: 0.2,
    };
    let plan = solved_partial_quad_strip_insert::build(&source, &faces, &params).unwrap();
    let mesh = evaluate_reference(&plan).unwrap();
    assert_eq!(mesh.faces[&outside], source.faces[&outside]);
    for (id, p) in &source.vertices {
        assert_eq!(mesh.vertices[id], *p);
    }
    assert_eq!(plan.vertex_roles["row"].len(), 4);
    assert_eq!(plan.edge_roles["row"].len(), 3);
    let row = &plan.vertex_roles["row"];
    for id in &row[1..3] {
        let p = mesh.vertices[id];
        assert_eq!(p[0], 0.5);
        assert_eq!(p[2], 0.1);
    }
    for id in &plan.output_roles["patch"] {
        assert_eq!(mesh.faces[id].material, 7);
        assert_eq!(mesh.faces[id].shading, FaceShading::Smooth);
        assert!(mesh.game_attributes.uv1.contains_key(id));
        assert!(mesh.game_attributes.colors.contains_key(id));
    }
    let edge = *source
        .edges
        .iter()
        .find(|(_, e)| {
            e.vertices.iter().all(|v| source.vertices[v][1] == 0.)
                && e.vertices.iter().all(|v| source.vertices[v][0] <= 1.)
        })
        .unwrap()
        .0;
    let mut protected = source.clone();
    protected.edges.get_mut(&edge).unwrap().seam = true;
    assert!(solved_partial_quad_strip_insert::build(&protected, &faces, &params).is_err());
    params.max_distance = 0.001;
    assert!(solved_partial_quad_strip_insert::build(&source, &faces, &params).is_err());
}
