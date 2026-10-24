use mesh_model::{quad_corner_bevel::*, *};

fn fixture(bent: bool) -> (PolyMesh, Vec<EdgeId>, VertexId) {
    // Full 4x4 mesh leaves twelve untouched quads outside the four-quad star.
    let mut obj = String::new();
    for y in -2..=2 {
        for x in -2..=2 {
            obj.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for y in 0..4 {
        for x in 0..4 {
            let a = y * 5 + x + 1;
            obj.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 6, a + 5));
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
                    [(p[0] + 2.) * 0.25, (p[1] + 2.) * 0.25, 0.5, 1.]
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
            if !e.vertices.contains(&center) {
                return None;
            }
            let p = mesh.vertices[e.vertices.iter().find(|&&v| v != center).unwrap()];
            ((p[0] == 1. && p[1] == 0.) || (p[0] == 0. && p[1] == 1.)).then_some(id)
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
fn close(a: [f32; 3], b: [f64; 3]) {
    for k in 0..3 {
        assert!((f64::from(a[k]) - b[k]).abs() < 1e-7, "{a:?} {b:?}");
    }
}
#[test]
fn planar_miter_and_patch_have_independent_positions_and_disk_topology() {
    let (source, edges, center) = fixture(false);
    // These adjacent edges share one quad: the old straight-chain primitive rejects them.
    assert!(
        quad_chain_bevel::build(
            &source,
            &edges,
            &quad_chain_bevel::Params {
                width: 0.2,
                profile: params(Junction::Miter).profile
            }
        )
        .is_err()
    );
    for choice in [Junction::Miter, Junction::Patch] {
        let p = params(choice);
        let plan = build(&source, &edges, &p).unwrap();
        let mesh = evaluate_reference(&plan).unwrap();
        validate(&mesh).unwrap();
        assert!(!mesh.vertices.contains_key(&center));
        assert_eq!(plan.output_roles["shoulders"].len(), 4);
        assert_eq!(plan.output_roles["tips"].len(), 8);
        assert_eq!(
            plan.output_roles["junction"].len(),
            if choice == Junction::Patch { 4 } else { 0 }
        );
        assert_eq!(
            plan.output_roles["faces"].len(),
            if choice == Junction::Patch { 16 } else { 12 }
        );
        for (j, [l, r]) in p.profile.iter().copied().enumerate() {
            let ids = &plan.vertex_roles[&format!("profile_{j}")];
            let base = 0.2 * (l - r);
            let q = 1. - l - r;
            if choice == Junction::Miter || j == 0 || j + 1 == p.profile.len() {
                assert_eq!(ids.len(), 1);
                close(mesh.vertices[&ids[0]], [base, base, 0.]);
            } else {
                assert_eq!(ids.len(), 2);
                let actual = ids.iter().map(|v| mesh.vertices[v]).collect::<Vec<_>>();
                assert!(actual.iter().any(|&a| {
                    (f64::from(a[0]) - (base + 0.1 * q)).abs() < 1e-7
                        && (f64::from(a[1]) - (base - 0.1 * q)).abs() < 1e-7
                }));
                assert!(actual.iter().any(|&a| {
                    (f64::from(a[0]) - (base - 0.1 * q)).abs() < 1e-7
                        && (f64::from(a[1]) - (base + 0.1 * q)).abs() < 1e-7
                }));
            }
        }
        assert_eq!(
            mesh.vertices.len() as isize - mesh.edges.len() as isize + mesh.faces.len() as isize,
            1
        );
        // Every represented face remains positively oriented; the whole planar domain retains area16.
        let mut area = 0.;
        for f in mesh.faces.values() {
            for t in face_triangles(&mesh, f).unwrap() {
                let [a, b, c] = t.map(|i| mesh.vertices[&f.vertices[i]]);
                let z = f64::from(b[0] - a[0]) * f64::from(c[1] - a[1])
                    - f64::from(b[1] - a[1]) * f64::from(c[0] - a[0]);
                assert!(z > 0.);
                area += 0.5 * z;
            }
        }
        assert!((area - 16.).abs() < 1e-6);
        let mut reversed = edges.clone();
        reversed.reverse();
        assert_eq!(plan, build(&source, &reversed, &p).unwrap());
    }
}
#[test]
fn bent_corner_retains_outer_fields_policies_and_continues_through_subdivision() {
    let (mut source, edges, center) = fixture(true);
    for (&id, e) in &mut source.edges {
        if !edges.contains(&id) {
            e.seam = true;
            e.crease = 1.;
        }
    }
    for choice in [Junction::Miter, Junction::Patch] {
        let plan = build(&source, &edges, &params(choice)).unwrap();
        let mesh = evaluate_reference(&plan).unwrap();
        validate(&mesh).unwrap();
        // Independent bilinear saddle values: radial lengths set x/y fractions;
        // the cross term changes sign in the two arm-side quadrants.
        let x = 0.2 / (1.0f64 + 0.18f64.powi(2)).sqrt();
        let y = 0.2 / (1.0f64 + 0.11f64.powi(2)).sqrt();
        let zi = 0.18 * x + 0.11 * y + 0.03 * x * y;
        let zk = 0.18 * x + 0.11 * y - 0.03 * x * y;
        for (j, [l, r]) in params(choice).profile.into_iter().enumerate() {
            let expected = (l + r) * zi
                + if choice == Junction::Patch {
                    0.5 * (1. - l - r) * zk
                } else {
                    0.
                };
            for id in &plan.vertex_roles[&format!("profile_{j}")] {
                assert!((f64::from(mesh.vertices[id][2]) - expected).abs() < 1e-7);
            }
        }
        for (&id, face) in &source.faces {
            if !face.vertices.contains(&center) {
                assert_eq!(mesh.faces[&id], *face);
                assert_eq!(
                    mesh.game_attributes.uv1[&id],
                    source.game_attributes.uv1[&id]
                );
                assert_eq!(
                    mesh.game_attributes.colors[&id],
                    source.game_attributes.colors[&id]
                );
            }
        }
        for (&id, p) in &source.vertices {
            if id != center {
                assert_eq!(mesh.vertices[&id], *p);
            }
        }
        for (&id, e) in &source.edges {
            if let Some(retained) = mesh.edges.get(&id) {
                assert_eq!(retained, e);
            }
        }
        for &id in &plan.output_roles["faces"] {
            assert_eq!(mesh.faces[&id].material, 4);
            assert_eq!(mesh.faces[&id].shading, FaceShading::Smooth);
            assert!(mesh.game_attributes.uv1.contains_key(&id));
            assert!(mesh.game_attributes.colors.contains_key(&id));
            assert!(!plan.provenance[&id].is_empty());
        }
        // Both unselected radial edges have unique shortened descendants with policies.
        let outer = plan.vertex_roles["rail_outer"][0];
        let count = mesh
            .edges
            .values()
            .filter(|e| {
                e.vertices.contains(&outer)
                    && e.vertices.iter().any(|v| {
                        source.vertices.get(v).is_some_and(|p| {
                            (p[0] == -1. && p[1] == 0.) || (p[0] == 0. && p[1] == -1.)
                        })
                    })
            })
            .inspect(|e| {
                assert!(e.seam);
                assert_eq!(e.crease, 1.);
            })
            .count();
        assert_eq!(count, 2);
        let divided = evaluate_reference(&plan_fn(
            &mesh,
            Operation::Subdivide {
                faces: mesh.faces.keys().copied().collect(),
            },
        ))
        .unwrap();
        validate(&divided).unwrap();
        assert!(divided.faces.values().all(|f| f.vertices.len() == 4));
    }
}
fn plan_fn(mesh: &PolyMesh, operation: Operation) -> OperationPlan {
    plan(mesh, &operation).unwrap()
}
#[test]
fn bounded_topology_parameters_fields_and_precision_reject_atomically() {
    let (source, edges, center) = fixture(true);
    let saved = source.clone();
    for width in [0., -1., f64::NAN, f64::INFINITY, 1e-14, 0.6] {
        let mut p = params(Junction::Miter);
        p.width = width;
        assert!(build(&source, &edges, &p).is_err(), "{width}");
        assert_eq!(source, saved);
    }
    for profile in [
        vec![],
        vec![[1., 0.], [0.6, 0.6], [0., 1.]],
        vec![[1., 0.], [0.2, 0.2], [0.3, 0.4], [0., 1.]],
    ] {
        let mut p = params(Junction::Miter);
        p.profile = profile;
        assert!(build(&source, &edges, &p).is_err());
    }
    for selected in [
        vec![],
        vec![edges[0]],
        vec![edges[0], edges[0]],
        vec![edges[0], EdgeId(u64::MAX)],
    ] {
        assert!(build(&source, &selected, &params(Junction::Miter)).is_err());
    }
    let opposite = source
        .edges
        .iter()
        .find(|(_, e)| {
            e.vertices.contains(&center)
                && e.vertices
                    .iter()
                    .any(|v| source.vertices[v][0] == -1. && source.vertices[v][1] == 0.)
        })
        .unwrap()
        .0;
    let positive_x = source
        .edges
        .iter()
        .find(|(_, e)| {
            e.vertices.contains(&center)
                && e.vertices
                    .iter()
                    .any(|v| source.vertices[v][0] == 1. && source.vertices[v][1] == 0.)
        })
        .unwrap()
        .0;
    assert!(build(&source, &[*opposite, *positive_x], &params(Junction::Miter)).is_err());
    for j in [Junction::Miter, Junction::Patch] {
        let mut bad = source.clone();
        bad.edges.get_mut(&edges[0]).unwrap().seam = true;
        let saved = bad.clone();
        assert!(build(&bad, &edges, &params(j)).is_err());
        assert_eq!(bad, saved);
        let mut bad = source.clone();
        let owner = *bad
            .faces
            .iter()
            .find(|(_, f)| f.vertices.contains(&center))
            .unwrap()
            .0;
        bad.faces.get_mut(&owner).unwrap().material += 1;
        assert!(build(&bad, &edges, &params(j)).is_err());
        let mut bad = source.clone();
        let corner = bad.faces[&owner]
            .vertices
            .iter()
            .position(|&v| v == center)
            .unwrap();
        bad.game_attributes.colors.get_mut(&owner).unwrap()[corner][0] += 0.1;
        assert!(build(&bad, &edges, &params(j)).is_err());
        let mut bad = source.clone();
        for p in bad.vertices.values_mut() {
            p[0] += 1e7;
        }
        let saved = bad.clone();
        assert!(build(&bad, &edges, &params(j)).is_err());
        assert_eq!(bad, saved);
    }
    let mut p = params(Junction::Patch);
    p.profile = vec![[1., 0.], [0., 1.]];
    assert!(build(&source, &edges, &p).is_err());
    p.profile = vec![[1., 0.], [0.5, 0.5], [0., 1.]];
    assert!(build(&source, &edges, &p).is_err());
}

#[test]
fn shoulder_uv_channels_never_import_another_source_face_chart() {
    let (mut source, edges, center) = fixture(true);
    for (&id, f) in &mut source.faces {
        let chart = id.0 as f32 * 10.;
        for uv in &mut f.corner_uvs {
            uv[0] += chart;
            uv[1] -= chart;
        }
        for uv in source.game_attributes.uv1.get_mut(&id).unwrap() {
            uv[0] -= chart;
            uv[1] += chart;
        }
    }
    for junction in [Junction::Miter, Junction::Patch] {
        let p = build(&source, &edges, &params(junction)).unwrap();
        let mesh = evaluate_reference(&p).unwrap();
        for id in &p.output_roles["shoulders"] {
            let owner = p.provenance[id][0];
            let parent = &source.faces[&owner];
            let f = &mesh.faces[id];
            let has_positive_x = parent
                .vertices
                .iter()
                .any(|v| source.vertices[v][0] == 1. && source.vertices[v][1] == 0.);
            let has_positive_y = parent
                .vertices
                .iter()
                .any(|v| source.vertices[v][0] == 0. && source.vertices[v][1] == 1.);
            let adjacent = has_positive_x != has_positive_y;
            let old_center = parent.vertices.iter().position(|&v| v == center).unwrap();
            for (k, v) in f.vertices.iter().enumerate() {
                if let Some(old) = parent.vertices.iter().position(|w| w == v) {
                    assert_eq!(f.corner_uvs[k], parent.corner_uvs[old]);
                    assert_eq!(
                        mesh.game_attributes.uv1[id][k],
                        source.game_attributes.uv1[&owner][old]
                    );
                } else if adjacent {
                    assert_eq!(f.corner_uvs[k], parent.corner_uvs[old_center]);
                    assert_eq!(
                        mesh.game_attributes.uv1[id][k],
                        source.game_attributes.uv1[&owner][old_center]
                    );
                } else {
                    let chart = owner.0 as f32 * 10.;
                    assert!((f.corner_uvs[k][0] - chart).abs() < 1.);
                    assert!((mesh.game_attributes.uv1[id][k][0] + chart).abs() < 1.);
                }
            }
        }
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
    for j in [Junction::Miter, Junction::Patch] {
        assert!(
            matches!(
                build(&source, &edges, &params(j)),
                Err(ModelError::Intersection { .. })
            ),
            "{j:?}"
        );
        assert_eq!(source, saved);
    }
}
