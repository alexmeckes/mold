use mesh_model::{connected_quad_bevel::*, *};

fn fixture(bent: bool) -> (PolyMesh, Vec<EdgeId>, VertexId) {
    // Full 4x4 mesh leaves twelve untouched quads outside the four-quad star.
    let mut obj = String::new();
    for y in -4..=4 {
        for x in -4..=4 {
            obj.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for y in 0..8 {
        for x in 0..8 {
            let a = y * 9 + x + 1;
            obj.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 10, a + 9));
        }
    }
    let mut mesh = obj::import_obj(&obj, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for p in mesh.vertices.values_mut() {
        if bent {
            p[2] = 0.18 * p[0].abs() + 0.11 * p[1].abs() + 0.03 * p[0] * p[1];
        }
    }
    for (&id, f) in &mut mesh.faces {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        f.material = 4;
        f.shading = FaceShading::Smooth;
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| {
                let p = mesh.vertices[v];
                [p[0], p[1]]
            })
            .collect();
        mesh.game_attributes.uv1.insert(
            id,
            f.corner_uvs.iter().map(|v| v.map(|x| x * 0.25)).collect(),
        );
        mesh.game_attributes.colors.insert(
            id,
            f.vertices
                .iter()
                .map(|v| {
                    let p = mesh.vertices[v];
                    [(p[0] + 4.) * 0.125, (p[1] + 4.) * 0.125, 0.5, 1.]
                })
                .collect(),
        );
    }
    let center = *mesh
        .vertices
        .iter()
        .find(|(_, p)| p[0] == 0. && p[1] == 0.)
        .unwrap()
        .0;
    let edges = mesh
        .edges
        .iter()
        .filter_map(|(&id, e)| {
            let [a, b] = e.vertices.map(|v| mesh.vertices[&v]);
            ((a[1] == 0. && b[1] == 0. && a[0] >= 0. && b[0] >= 0. && a[0] <= 3. && b[0] <= 3.)
                || (a[0] == 0.
                    && b[0] == 0.
                    && a[1] >= 0.
                    && b[1] >= 0.
                    && a[1] <= 3.
                    && b[1] <= 3.))
                .then_some(id)
        })
        .collect();
    validate(&mesh).unwrap();
    (mesh, edges, center)
}

fn params(junction: Junction) -> Params {
    Params {
        width: 0.2,
        profile: vec![
            [1., 0.],
            [0.5625, 0.0625],
            [0.25, 0.25],
            [0.0625, 0.5625],
            [0., 1.],
        ],
        junction,
    }
}
#[test]
fn extended_miter_and_patch_are_connected_and_preserve_area_and_attachments() {
    for bent in [false, true] {
        let (source, edges, center) = fixture(bent);
        for junction in [Junction::Miter, Junction::Patch] {
            let p = build(&source, &edges, &params(junction)).unwrap();
            let mesh = evaluate_reference(&p).unwrap();
            validate(&mesh).unwrap();
            assert!(!mesh.vertices.contains_key(&center));
            assert_eq!(p.output_roles["arm_a"].len(), 12);
            assert_eq!(p.output_roles["arm_b"].len(), 12);
            assert_eq!(p.output_roles["tips"].len(), 8);
            assert_eq!(p.output_roles["shoulders"].len(), 12);
            assert_eq!(
                p.output_roles["junction"].len(),
                if junction == Junction::Patch { 4 } else { 0 }
            );
            assert_eq!(
                mesh.vertices.len() as isize - mesh.edges.len() as isize
                    + mesh.faces.len() as isize,
                1
            );
            for (&id, face) in &source.faces {
                if !p.provenance.values().any(|owners| owners.contains(&id)) {
                    assert_eq!(mesh.faces[&id], *face);
                    assert_eq!(
                        mesh.game_attributes.uv1[&id],
                        source.game_attributes.uv1[&id]
                    );
                }
            }
            for tip in &p.vertex_roles["tips"] {
                assert_eq!(mesh.vertices[tip], source.vertices[tip]);
                assert!(
                    source
                        .faces
                        .iter()
                        .any(|(id, f)| f.vertices.contains(tip) && mesh.faces.contains_key(id))
                );
            }
            for (&id, e) in &source.edges {
                if let Some(new) = mesh.edges.get(&id) {
                    assert_eq!(e, new);
                }
            }
            for id in &p.output_roles["faces"] {
                assert_eq!(mesh.faces[id].material, 4);
                assert_eq!(mesh.faces[id].shading, FaceShading::Smooth);
                assert!(mesh.game_attributes.uv1.contains_key(id));
                assert!(mesh.game_attributes.colors.contains_key(id));
            }
            if !bent {
                let mut area = 0.;
                for f in mesh.faces.values() {
                    for t in face_triangles(&mesh, f).unwrap() {
                        let [a, b, c] = t.map(|i| mesh.vertices[&f.vertices[i]]);
                        let z = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
                        assert!(z > 0.);
                        area += f64::from(z) * 0.5;
                    }
                }
                assert!((area - 64.).abs() < 1e-5);
                // Away from the corner, an arm section has ordinary transverse setbacks.
                let row = &p.vertex_roles["profile_0"];
                assert!(row.iter().any(|id| mesh.vertices[id] == [2., 0.2, 0.]));
                let mid = &p.vertex_roles["profile_2"];
                assert!(mid.iter().any(|id| mesh.vertices[id] == [2., 0., 0.]));
            }
            let mut reversed = edges.clone();
            reversed.reverse();
            assert_eq!(p, build(&source, &reversed, &params(junction)).unwrap());
        }
    }
}
#[test]
fn invalid_width_marked_selection_and_extra_turn_reject_without_mutation() {
    let (source, edges, _) = fixture(true);
    let saved = source.clone();
    for width in [0., -1., f64::NAN, f64::INFINITY, 1e-14, 0.6] {
        let mut p = params(Junction::Patch);
        p.width = width;
        assert!(build(&source, &edges, &p).is_err());
        assert_eq!(source, saved);
    }
    let mut marked = source.clone();
    marked.edges.get_mut(&edges[0]).unwrap().crease = 1.;
    assert!(build(&marked, &edges, &params(Junction::Miter)).is_err());
    for selected in [
        vec![],
        edges[..2].to_vec(),
        vec![edges[0], edges[0]],
        vec![EdgeId(u64::MAX), edges[0]],
    ] {
        assert!(build(&source, &selected, &params(Junction::Patch)).is_err());
    }
    let mut extra = edges.clone();
    let edge = *source
        .edges
        .iter()
        .find(|(_, e)| {
            let p = e.vertices.map(|v| source.vertices[&v]);
            p.iter().any(|p| p[0] == 3. && p[1] == 0.) && p.iter().any(|p| p[0] == 3. && p[1] == 1.)
        })
        .unwrap()
        .0;
    extra.push(edge);
    assert!(build(&source, &extra, &params(Junction::Patch)).is_err());
}

#[test]
fn reflected_curved_collar_preserves_charts_and_subdivides() {
    let (mut source, edges, _) = fixture(true);
    for (&id, edge) in &mut source.edges {
        if !edges.contains(&id) {
            edge.seam = true;
            edge.crease = 1.;
        }
    }
    // Reflect the surface without changing combinatorial orientation; frames
    // reverse with the source. Give every owner an independent UV chart.
    for p in source.vertices.values_mut() {
        p[0] = -p[0];
    }
    for (&id, f) in &mut source.faces {
        let chart = id.0 as f32 * 10.;
        for uv in &mut f.corner_uvs {
            uv[0] += chart;
        }
        for uv in source.game_attributes.uv1.get_mut(&id).unwrap() {
            uv[1] += chart;
        }
    }
    for junction in [Junction::Miter, Junction::Patch] {
        let plan = build(&source, &edges, &params(junction)).unwrap();
        let mesh = evaluate_reference(&plan).unwrap();
        for &id in &plan.output_roles["shoulders"] {
            let owner = plan.provenance[&id][0];
            let chart = owner.0 as f32 * 10.;
            for uv in &mesh.faces[&id].corner_uvs {
                assert!((uv[0] - chart).abs() < 5.);
            }
            for uv in &mesh.game_attributes.uv1[&id] {
                assert!((uv[1] - chart).abs() < 5.);
            }
        }
        let divided = evaluate_reference(
            &mesh_model::plan(
                &mesh,
                &Operation::Subdivide {
                    faces: mesh.faces.keys().copied().collect(),
                },
            )
            .unwrap(),
        )
        .unwrap();
        validate(&divided).unwrap();
        assert!(divided.faces.values().all(|f| f.vertices.len() == 4));
    }
}

#[test]
fn generated_junction_contact_with_untouched_face_rejects() {
    let (mut source, edges, _) = fixture(true);
    let mut vertices = vec![];
    for point in [
        [-0.025, -0.025, 0.015],
        [0.025, -0.025, 0.015],
        [0., 0.025, 0.08],
    ] {
        let id = VertexId(source.next_id);
        source.next_id += 1;
        source.vertices.insert(id, point);
        vertices.push(id);
    }
    let owner = FaceId(source.next_id);
    source.next_id += 1;
    source.faces.insert(
        owner,
        PolyFace {
            vertices: vertices.clone(),
            corner_uvs: vec![[0., 0.], [1., 0.], [0., 1.]],
            material: 0,
            shading: FaceShading::Flat,
            quad_diagonal: None,
            hole_starts: vec![],
            hole_names: vec![],
        },
    );
    for i in 0..3 {
        let id = EdgeId(source.next_id);
        source.next_id += 1;
        source.edges.insert(
            id,
            PolyEdge {
                vertices: [vertices[i], vertices[(i + 1) % 3]],
                seam: false,
                crease: 0.,
            },
        );
    }
    validate(&source).unwrap();
    let saved = source.clone();
    for junction in [Junction::Miter, Junction::Patch] {
        assert!(matches!(
            build(&source, &edges, &params(junction)),
            Err(ModelError::Intersection { .. })
        ));
        assert_eq!(source, saved);
    }
}
