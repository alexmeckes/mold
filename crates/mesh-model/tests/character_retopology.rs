use mesh_model::{character_retopology::*, character_topology::ReferenceSurface, *};

fn import(text: &str) -> PolyMesh {
    obj::import_obj(text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh
}
fn reference(mesh: PolyMesh) -> ReferenceSurface {
    ReferenceSurface {
        faces: mesh.faces.keys().copied().collect(),
        mesh,
        max_distance: 0.5,
    }
}
fn plane_reference() -> ReferenceSurface {
    reference(import(
        "v -4 -4 0\nv 4 -4 0\nv 4 4 0\nv -4 4 0\nf 1 2 3 4\n",
    ))
}
fn sheet() -> PolyMesh {
    import("v -1 -1 0\nv 0 -1 0\nv 0 0 0\nv 0 1 0\nv -1 1 0\nf 1 2 3\nf 1 3 4 5\n")
}
fn edge_where(mesh: &PolyMesh, predicate: impl Fn([f32; 3]) -> bool) -> Vec<EdgeId> {
    mesh.edges
        .iter()
        .filter_map(|(&id, e)| {
            e.vertices
                .iter()
                .all(|v| predicate(mesh.vertices[v]))
                .then_some(id)
        })
        .collect()
}
fn assert_source_retained(source: &PolyMesh, out: &PolyMesh) {
    for (&id, &p) in &source.vertices {
        assert_eq!(out.vertices[&id], p);
    }
    for (&id, f) in &source.faces {
        assert_eq!(&out.faces[&id], f);
    }
    for (&id, e) in &source.edges {
        assert_eq!(&out.edges[&id], e);
    }
    for (&id, c) in &source.game_attributes.colors {
        assert_eq!(&out.game_attributes.colors[&id], c);
    }
    for (&id, c) in &source.game_attributes.uv1 {
        assert_eq!(&out.game_attributes.uv1[&id], c);
    }
}
fn area(mesh: &PolyMesh) -> f64 {
    mesh.faces
        .values()
        .flat_map(|f| {
            face_triangles(mesh, f)
                .unwrap()
                .into_iter()
                .map(move |t| t.map(|i| mesh.vertices[&f.vertices[i]]))
        })
        .map(|p| {
            let a: [f64; 3] = std::array::from_fn(|k| f64::from(p[1][k]) - f64::from(p[0][k]));
            let b: [f64; 3] = std::array::from_fn(|k| f64::from(p[2][k]) - f64::from(p[0][k]));
            let n = [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ];
            n.iter().map(|v| v * v).sum::<f64>().sqrt() * 0.5
        })
        .sum()
}
fn add_fields(mesh: &mut PolyMesh) {
    for (&id, f) in &mut mesh.faces {
        f.material = 7;
        f.shading = FaceShading::Smooth;
        mesh.game_attributes.uv1.insert(id, f.corner_uvs.clone());
        mesh.game_attributes
            .colors
            .insert(id, vec![[0.2, 0.4, 0.8, 1.]; f.vertices.len()]);
    }
    for e in mesh.edges.values_mut() {
        e.crease = 0.25;
    }
}
#[test]
fn strip_projects_one_connected_frontier_preserves_fields_and_continues() {
    let mut source = sheet();
    add_fields(&mut source);
    let edges = edge_where(&source, |p| p[0] == 0.);
    let params = StripParameters {
        anchor: [0., -1., 0.],
        anchor_tolerance: 0.001,
        frontier: vec![[1., -1., 0.2], [1., 0., 0.2], [1., 1., 0.2]],
    };
    let p = extrude_strip(&source, &edges, &params, &plane_reference()).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(p.output_roles["strip"].len(), 2);
    assert_eq!(p.vertex_roles["projected"].len(), 3);
    assert_eq!(p.edge_roles["frontier"].len(), 2);
    assert!((area(&out) - 4.).abs() < 1e-6);
    assert_source_retained(&source, &out);
    for id in &p.output_roles["strip"] {
        assert_eq!(out.faces[id].material, 7);
        assert_eq!(out.faces[id].shading, FaceShading::Smooth);
        assert_eq!(out.game_attributes.uv1[id], out.faces[id].corner_uvs);
        assert_eq!(out.game_attributes.colors[id], vec![[0.2, 0.4, 0.8, 1.]; 4]);
        assert_eq!(p.provenance[id].len(), 1);
    }
    for &v in &p.vertex_roles["projected"] {
        assert_eq!(out.vertices[&v][0], 1.);
        assert_eq!(out.vertices[&v][2], 0.);
    }
    for (&id, e) in &out.edges {
        if !source.edges.contains_key(&id) {
            assert!(e.seam);
            assert_eq!(e.crease, 0.);
        }
    }
    let next = StripParameters {
        anchor: [1., -1., 0.],
        anchor_tolerance: 0.001,
        frontier: vec![[2., -1., 0.1], [2., 0., 0.1], [2., 1., 0.1]],
    };
    let continued =
        extrude_strip(&out, &p.edge_roles["frontier"], &next, &plane_reference()).unwrap();
    assert_eq!(continued.output_roles["strip"].len(), 2);
    assert!((area(&evaluate_reference(&continued).unwrap()) - 6.).abs() < 1e-6);
}
#[test]
fn closed_strip_requires_no_repeated_endpoint_and_keeps_boundary_ids() {
    let source = import("v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nf 1 2 3 4\n");
    let edges = source.edges.keys().copied().collect::<Vec<_>>();
    let params = StripParameters {
        anchor: [-1., -1., 0.],
        anchor_tolerance: 0.001,
        frontier: vec![
            [-2., -2., 0.1],
            [2., -2., 0.1],
            [2., 2., 0.1],
            [-2., 2., 0.1],
        ],
    };
    let p = extrude_strip(&source, &edges, &params, &plane_reference()).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(p.output_roles["strip"].len(), 4);
    assert_eq!(p.edge_roles["boundary"], edges);
    assert!((area(&out) - 16.).abs() < 1e-6);
    assert_source_retained(&source, &out);
    let mut bad = params;
    bad.frontier.push(bad.frontier[0]);
    assert!(extrude_strip(&source, &edges, &bad, &plane_reference()).is_err());
}
fn bridge_source() -> PolyMesh {
    import(
        "v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nv -1 -1 2\nv 1 -1 2\nv 1 1 2\nv -1 1 2\nf 1 2 3 4\nf 8 7 6 5\n",
    )
}
fn bridge_reference() -> ReferenceSurface {
    reference(import(
        "v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nv -1 -1 2\nv 1 -1 2\nv 1 1 2\nv -1 1 2\nf 1 2 6 5\nf 2 3 7 6\nf 3 4 8 7\nf 4 1 5 8\n",
    ))
}
fn bridge_params() -> BridgeParameters {
    BridgeParameters {
        first_anchor: [-1., -1., 0.],
        second_anchor: [-1., -1., 2.],
        anchor_tolerance: 0.001,
        controls: [[0., 0., 2. / 3.], [0., 0., 4. / 3.]],
        segments: 2,
    }
}
#[test]
fn equal_count_bridge_keeps_endpoint_loops_closes_body_and_transfers_fields() {
    let mut source = bridge_source();
    add_fields(&mut source);
    let a = edge_where(&source, |p| p[2] == 0.);
    let b = edge_where(&source, |p| p[2] == 2.);
    let p = bridge_loops(&source, &a, &b, &bridge_params(), &bridge_reference()).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_source_retained(&source, &out);
    assert_eq!(p.output_roles["bridge"].len(), 8);
    assert_eq!(p.vertex_roles["projected"].len(), 4);
    assert_eq!(p.edge_roles["first"], a);
    assert_eq!(p.edge_roles["second"], b);
    assert!((area(&out) - 24.).abs() < 1e-6);
    for &v in &p.vertex_roles["projected"] {
        assert_eq!(out.vertices[&v][2], 1.);
    }
    for e in out.edges.values() {
        assert_eq!(
            out.faces
                .values()
                .filter(|f| e.vertices.iter().all(|v| f.vertices.contains(v)))
                .count(),
            2
        );
    }
    for id in &p.output_roles["bridge"] {
        assert_eq!(p.provenance[id].len(), 2);
        assert!(out.game_attributes.uv1.contains_key(id));
        assert!(out.game_attributes.colors.contains_key(id));
    }
}
#[test]
fn bridge_projects_inserted_ring_and_rejects_incompatible_channels() {
    let source = bridge_source();
    let a = edge_where(&source, |p| p[2] == 0.);
    let b = edge_where(&source, |p| p[2] == 2.);
    let mut params = bridge_params();
    params.controls[0][0] = 0.25;
    params.controls[1][0] = 0.25;
    let p = bridge_loops(&source, &a, &b, &params, &bridge_reference()).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert!(
        p.vertex_roles["projected"]
            .iter()
            .any(|v| out.vertices[v] == [1., -1., 1.])
    );
    assert!(
        p.vertex_roles["projected"]
            .iter()
            .any(|v| out.vertices[v] == [-0.8125, -1., 1.])
    );
    assert_source_retained(&source, &out);
    let mut bad = source.clone();
    let id = *bad.faces.keys().next().unwrap();
    bad.game_attributes.uv1.insert(id, vec![[0., 0.]; 4]);
    assert!(bridge_loops(&bad, &a, &b, &params, &bridge_reference()).is_err());
}
fn patch_source(n: usize) -> PolyMesh {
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
    let mut text = String::new();
    for z in [0., -1.] {
        for [x, y] in &ring {
            text.push_str(&format!("v {x} {y} {z}\n"));
        }
    }
    for i in 0..ring.len() {
        let j = (i + 1) % ring.len();
        text.push_str(&format!(
            "f {} {} {} {}\n",
            ring.len() + i + 1,
            ring.len() + j + 1,
            j + 1,
            i + 1
        ));
    }
    import(&text)
}
fn patch_params() -> NonplanarQuadFillParameters {
    NonplanarQuadFillParameters {
        corners: [[-1., -1., 0.], [1., -1., 0.], [1., 1., 0.], [-1., 1., 0.]],
        anchor_tolerance: 0.001,
        projection_normal: [0., 0., 1.],
        bulge: [0., 0., 0.2],
        tangents: [[0.; 3]; 4],
        material: 19,
    }
}
#[test]
fn projected_grid_fill_retains_boundary_and_projects_only_new_interior() {
    let mut source = patch_source(2);
    add_fields(&mut source);
    let edges = edge_where(&source, |p| p[2] == 0.);
    let p = fill_patch(&source, &edges, &patch_params(), &plane_reference()).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_source_retained(&source, &out);
    assert_eq!(p.output_roles["fill"].len(), 4);
    assert_eq!(p.vertex_roles["interior"].len(), 1);
    assert_eq!(out.vertices[&p.vertex_roles["interior"][0]], [0., 0., 0.]);
    assert_eq!(p.vertex_roles["projected"], p.vertex_roles["interior"]);
    assert_eq!(p.edge_roles["boundary"], edges);
    assert!((area(&out) - 12.).abs() < 1e-6);
    for id in &p.output_roles["fill"] {
        assert_eq!(out.faces[id].material, 19);
        assert_eq!(out.faces[id].shading, FaceShading::Flat);
        assert_eq!(out.game_attributes.uv1[id], out.faces[id].corner_uvs);
        assert_eq!(out.game_attributes.colors[id], vec![[1.; 4]; 4]);
    }
}
#[test]
fn invalid_chain_reference_membership_and_off_surface_pins_reject_without_mutation() {
    let source = sheet();
    let before = source.clone();
    let edges = edge_where(&source, |p| p[0] == 0.);
    let params = StripParameters {
        anchor: [0., -1., 0.],
        anchor_tolerance: 0.001,
        frontier: vec![[1., -1., 0.2], [1., 0., 0.2], [1., 1., 0.2]],
    };
    let mut bad = params.clone();
    bad.frontier.swap(0, 2);
    assert!(extrude_strip(&source, &edges, &bad, &plane_reference()).is_err());
    bad = params.clone();
    bad.anchor = [0., 1., 0.];
    assert!(extrude_strip(&source, &edges, &bad, &plane_reference()).is_err());
    assert!(extrude_strip(&source, &[edges[0], edges[0]], &params, &plane_reference()).is_err());
    let mut target = plane_reference();
    target.faces = vec![FaceId(u64::MAX)];
    assert!(extrude_strip(&source, &edges, &params, &target).is_err());
    let mut off = source.clone();
    for p in off.vertices.values_mut() {
        p[2] = 0.01;
    }
    assert!(extrude_strip(&off, &edges, &params, &plane_reference()).is_err());
    assert_eq!(source, before);
}
#[test]
fn bridge_and_patch_reject_bad_correspondence_counts_and_pinned_layers() {
    let source = bridge_source();
    let a = edge_where(&source, |p| p[2] == 0.);
    let b = edge_where(&source, |p| p[2] == 2.);
    let mut params = bridge_params();
    params.second_anchor = [1., 1., 2.];
    assert!(bridge_loops(&source, &a, &b, &params, &bridge_reference()).is_err());
    assert!(bridge_loops(&source, &a, &b[..3], &bridge_params(), &bridge_reference()).is_err());
    params = bridge_params();
    params.segments = 1;
    assert!(bridge_loops(&source, &a, &b, &params, &bridge_reference()).is_err());
    let sheet = patch_source(2);
    let edges = edge_where(&sheet, |p| p[2] == 0.);
    let mut p = patch_params();
    p.projection_normal = [0., 0., -1.];
    assert!(fill_patch(&sheet, &edges, &p, &plane_reference()).is_err());
    p = patch_params();
    p.corners.swap(1, 2);
    assert!(fill_patch(&sheet, &edges, &p, &plane_reference()).is_err());
    let mut off = sheet.clone();
    for point in off.vertices.values_mut() {
        point[2] += 0.01;
    }
    p = patch_params();
    for corner in &mut p.corners {
        corner[2] = 0.01;
    }
    assert!(fill_patch(&off, &edges, &p, &plane_reference()).is_err());
}

#[test]
fn curved_sampled_reference_changes_fill_interior_without_moving_pins() {
    let source = patch_source(2);
    let edges = edge_where(&source, |p| p[2] == 0.);
    let target = reference(import(
        "v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nv 0 0 0.25\nf 1 2 5\nf 2 3 5\nf 3 4 5\nf 4 1 5\n",
    ));
    let mut params = patch_params();
    params.bulge = [0., 0., 0.3];
    let p = fill_patch(&source, &edges, &params, &target).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_source_retained(&source, &out);
    assert_eq!(
        out.vertices[&p.vertex_roles["projected"][0]],
        [0., 0., 0.25]
    );
    assert!(
        p.output_roles["fill"]
            .iter()
            .all(|f| out.faces[f].quad_diagonal.is_some())
    );
}

#[test]
fn strip_projection_ignores_closer_unselected_reference_layer() {
    let source = sheet();
    let edges = edge_where(&source, |p| p[0] == 0.);
    let mut target = reference(import(
        "v -4 -4 0\nv 4 -4 0\nv 4 4 0\nv -4 4 0\nv -4 -4 0.19\nv 4 -4 0.19\nv 4 4 0.19\nv -4 4 0.19\nf 1 2 3 4\nf 5 6 7 8\n",
    ));
    target.faces.truncate(1);
    let params = StripParameters {
        anchor: [0., -1., 0.],
        anchor_tolerance: 0.001,
        frontier: vec![[1., -1., 0.2], [1., 0., 0.2], [1., 1., 0.2]],
    };
    let p = extrude_strip(&source, &edges, &params, &target).unwrap();
    let out = evaluate_reference(&p).unwrap();
    for v in &p.vertex_roles["projected"] {
        assert_eq!(out.vertices[v][2], 0.);
    }
}
