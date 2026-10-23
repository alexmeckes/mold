use mesh_model::{character_topology::*, *};

fn import(text: &str) -> PolyMesh {
    obj::import_obj(text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh
}
fn plane() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Plane { size: [4., 4.] }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn reference(mesh: PolyMesh) -> ReferenceSurface {
    ReferenceSurface {
        faces: mesh.faces.keys().copied().collect(),
        mesh,
        max_distance: 1.,
    }
}
fn hex_patch() -> PolyMesh {
    let mut mesh = import(
        "v -1 0 0\nv -0.5 -0.8660254 0\nv 0.5 -0.8660254 0\nv 1 0 0\nv 0.5 0.8660254 0\nv -0.5 0.8660254 0\nf 1 2 3 4\nf 4 5 6 1\n",
    );
    for (&id, f) in &mut mesh.faces {
        f.material = 11;
        f.shading = FaceShading::Smooth;
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| [mesh.vertices[v][0], mesh.vertices[v][1]])
            .collect();
        mesh.game_attributes.uv1.insert(
            id,
            f.corner_uvs.iter().map(|uv| uv.map(|x| x * 0.25)).collect(),
        );
        mesh.game_attributes.colors.insert(
            id,
            f.vertices
                .iter()
                .map(|v| [(mesh.vertices[v][0] + 1.) * 0.5, 0.2, 0.7, 1.])
                .collect(),
        );
    }
    mesh
}
fn shared(mesh: &PolyMesh) -> EdgeId {
    *mesh
        .edges
        .iter()
        .find(|(_, e)| {
            mesh.faces
                .values()
                .filter(|f| e.vertices.iter().all(|v| f.vertices.contains(v)))
                .count()
                == 2
        })
        .unwrap()
        .0
}
fn area(mesh: &PolyMesh) -> f64 {
    mesh.faces
        .values()
        .flat_map(|f| {
            face_triangles(mesh, f)
                .unwrap()
                .into_iter()
                .map(move |tri| tri.map(|i| mesh.vertices[&f.vertices[i]]))
        })
        .map(|p| {
            let a: [f64; 3] = std::array::from_fn(|k| f64::from(p[1][k]) - f64::from(p[0][k]));
            let b: [f64; 3] = std::array::from_fn(|k| f64::from(p[2][k]) - f64::from(p[0][k]));
            let n = [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ];
            n.iter().map(|x| x * x).sum::<f64>().sqrt() * 0.5
        })
        .sum()
}
#[test]
fn two_quad_rotation_preserves_hexagon_area_fields_and_moves_valence() {
    let mesh = hex_patch();
    let edge = shared(&mesh);
    let old = mesh.edges[&edge].vertices;
    for rotation in [1, 2] {
        let p = rotate_quad_edge(&mesh, edge, rotation).unwrap();
        let result = evaluate_reference(&p).unwrap();
        assert_eq!(result.vertices, mesh.vertices);
        assert_eq!(result.faces.len(), 2);
        assert!((area(&result) - 3. * 0.8660254).abs() < 1e-6);
        assert_eq!(p.edge_roles["rotated"].len(), 1);
        let new = result.edges[&p.edge_roles["rotated"][0]].vertices;
        assert!(old.iter().all(|v| !new.contains(v)));
        for &v in &old {
            assert_eq!(
                result
                    .edges
                    .values()
                    .filter(|e| e.vertices.contains(&v))
                    .count(),
                2
            );
        }
        for &v in &new {
            assert_eq!(
                result
                    .edges
                    .values()
                    .filter(|e| e.vertices.contains(&v))
                    .count(),
                3
            );
        }
        for (&id, f) in &result.faces {
            assert_eq!(f.material, 11);
            for (i, v) in f.vertices.iter().enumerate() {
                assert_eq!(
                    f.corner_uvs[i],
                    [result.vertices[v][0], result.vertices[v][1]]
                );
                assert_eq!(
                    result.game_attributes.uv1[&id][i],
                    f.corner_uvs[i].map(|x| x * 0.25)
                );
                assert_eq!(
                    result.game_attributes.colors[&id][i],
                    [(result.vertices[v][0] + 1.) * 0.5, 0.2, 0.7, 1.]
                );
            }
        }
    }
}
#[test]
fn rotation_rejects_seams_and_discontinuous_corner_fields() {
    let mut mesh = hex_patch();
    let edge = shared(&mesh);
    mesh.edges.get_mut(&edge).unwrap().seam = true;
    assert!(rotate_quad_edge(&mesh, edge, 1).is_err());
    mesh.edges.get_mut(&edge).unwrap().seam = false;
    let face = *mesh.faces.keys().next().unwrap();
    mesh.faces.get_mut(&face).unwrap().corner_uvs[0][0] += 0.5;
    assert!(rotate_quad_edge(&mesh, edge, 1).is_err());
}
#[test]
fn projection_is_restricted_to_authored_reference_membership() {
    let mesh = import(
        "v -2 -2 0\nv 2 -2 0\nv 2 2 0\nv -2 2 0\nv -2 -2 0.2\nv 2 -2 0.2\nv 2 2 0.2\nv -2 2 0.2\nf 1 2 3 4\nf 5 6 7 8\n",
    );
    let id = *mesh.faces.keys().next().unwrap();
    let mut target = ReferenceSurface {
        mesh,
        faces: vec![id],
        max_distance: 0.5,
    };
    let report = inspect_retopo_projection(&target, &[[0., 0., 0.19]]).unwrap();
    let hit = report.samples[0].as_ref().unwrap();
    assert_eq!(hit.face, id);
    assert_eq!(hit.normal_face, id);
    assert_eq!(hit.point, [0., 0., 0.]);
    assert!((hit.barycentric.iter().sum::<f64>() - 1.).abs() < 1e-12);
    target.max_distance = 0.1;
    assert!(inspect_retopo_projection(&target, &[[0., 0., 0.19]]).is_err());
    target.faces = vec![FaceId(u64::MAX)];
    assert!(inspect_retopo_projection(&target, &[[0., 0., 0.]]).is_err());
}
#[test]
fn drawn_quad_boundary_extrusion_and_relax_stay_on_reference() {
    let target = reference(plane());
    let empty = PolyMesh::default();
    let p = draw_quad(
        &empty,
        [
            [-1., -1., 0.2],
            [0., -1., 0.2],
            [0., 0., 0.2],
            [-1., 0., 0.2],
        ],
        &target,
        17,
    )
    .unwrap();
    let drawn = evaluate_reference(&p).unwrap();
    assert_eq!(drawn.faces.len(), 1);
    assert!(drawn.vertices.values().all(|p| p[2] == 0.));
    let edge = *drawn
        .edges
        .iter()
        .find(|(_, e)| e.vertices.iter().all(|v| drawn.vertices[v][0] == 0.))
        .unwrap()
        .0;
    let e = &drawn.edges[&edge];
    let f = drawn.faces.values().next().unwrap();
    let (i, j) = f
        .boundary_corner_pairs()
        .unwrap()
        .into_iter()
        .find(|&(i, j)| e.vertices.contains(&f.vertices[i]) && e.vertices.contains(&f.vertices[j]))
        .unwrap();
    let points = [f.vertices[i], f.vertices[j]].map(|v| [1., drawn.vertices[&v][1], 0.1]);
    let extruded = extrude_boundary_quad(&drawn, edge, points, &target).unwrap();
    let mesh = evaluate_reference(&extruded).unwrap();
    assert_eq!(mesh.faces.len(), 2);
    assert_eq!(mesh.vertices.len(), 6);
    assert!((area(&mesh) - 2.).abs() < 1e-6);
    assert_eq!(extruded.edge_roles["frontier"].len(), 1);
    let moved =
        relax_on_surface(&mesh, &extruded.vertex_roles["projected"], &target, 0.1, 2).unwrap();
    let result = evaluate_reference(&moved).unwrap();
    assert!(result.vertices.values().all(|p| p[2] == 0.));
    assert_eq!(drawn.vertices.len(), 4);
    assert!(draw_quad(&empty, [[0., 0., 2.]; 4], &target, 0).is_err());
    assert!(relax_on_surface(&mesh, &[], &target, 0.1, 2).is_err());
}
#[test]
fn subdivision_is_derived_with_matching_corner_fields() {
    let mut cage = plane();
    let id = *cage.faces.keys().next().unwrap();
    cage.game_attributes
        .colors
        .insert(id, vec![[0.25, 0.5, 0.75, 1.]; 4]);
    cage.game_attributes
        .uv1
        .insert(id, cage.faces[&id].corner_uvs.clone());
    let before = cage.clone();
    let evaluation = evaluate_subdivision(&cage, 2).unwrap();
    assert_eq!(evaluation.cage, before);
    assert_eq!(cage, before);
    assert_eq!(evaluation.mesh.faces.len(), 16);
    assert_eq!(evaluation.mesh.game_attributes.uv1.len(), 16);
    for (&id, f) in &evaluation.mesh.faces {
        assert_eq!(f.corner_uvs, evaluation.mesh.game_attributes.uv1[&id]);
        assert_eq!(
            evaluation.mesh.game_attributes.colors[&id],
            vec![[0.25, 0.5, 0.75, 1.]; 4]
        );
    }
    assert!(evaluate_subdivision(&cage, 5).is_err());
}
#[test]
fn multires_detail_replays_and_rebuild_retains_residuals_or_rejects() {
    let cage = plane();
    let mut hierarchy = MultiresHierarchy::new(cage.clone(), 2).unwrap();
    let level1 = evaluate_subdivision(&cage, 1).unwrap();
    let vertex = *level1
        .mesh
        .vertices
        .iter()
        .find(|(_, p)| **p == [0., 0., 0.])
        .unwrap()
        .0;
    hierarchy.set_detail(1, vertex, [0., 0., 0.1]).unwrap();
    hierarchy.set_detail(2, vertex, [0., 0., 0.03]).unwrap();
    assert_eq!(hierarchy.detail.len(), 2);
    let result = hierarchy.evaluate().unwrap();
    assert!(result.mesh.vertices.values().any(|p| p[2] > 0.));
    assert_eq!(result.cage, cage);
    let replay: MultiresHierarchy =
        serde_json::from_str(&serde_json::to_string(&hierarchy).unwrap()).unwrap();
    assert_eq!(result, replay.evaluate().unwrap());
    let mut translated = cage.clone();
    for p in translated.vertices.values_mut() {
        p[2] += 1.;
    }
    let rebuilt = hierarchy.rebuild(translated).unwrap();
    assert_eq!(rebuilt.detail, hierarchy.detail);
    let out = rebuilt.evaluate().unwrap().mesh;
    for (id, p) in result.mesh.vertices {
        assert!((out.vertices[&id][2] - p[2] - 1.).abs() < 2e-6);
    }
    let mut changed = cage.clone();
    changed.next_id += 1;
    assert!(hierarchy.rebuild(changed).is_err());
    let before = hierarchy.clone();
    assert!(
        hierarchy
            .set_detail(1, VertexId(u64::MAX), [0.; 3])
            .is_err()
    );
    assert_eq!(hierarchy, before);
    let mut unsupported = hierarchy.clone();
    unsupported.version = 2;
    assert!(unsupported.evaluate().is_err());
    assert!(unsupported.rebuild(cage.clone()).is_err());
    let mut detached = hierarchy.clone();
    detached.cage.next_id += 1;
    assert!(detached.evaluate().is_err());
    let mut malformed = hierarchy.clone();
    malformed.detail.push(malformed.detail[0].clone());
    assert!(malformed.evaluate().is_err());
}

#[test]
fn curved_quad_rotation_retains_cage_samples_and_uses_valid_diagonals() {
    let mut cage = hex_patch();
    for p in cage.vertices.values_mut() {
        p[2] = 0.1 * p[0] * p[0];
    }
    for f in cage.faces.values_mut() {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    }
    validate(&cage).unwrap();
    let before = cage.clone();
    for rotation in [1, 2] {
        let p = rotate_quad_edge(&cage, shared(&cage), rotation).unwrap();
        let out = evaluate_reference(&p).unwrap();
        assert_eq!(out.vertices, before.vertices);
        assert!(out.faces.values().all(|f| f.quad_diagonal.is_some()));
        assert!(
            out.faces
                .values()
                .all(|f| face_triangles(&out, f).unwrap().len() == 2)
        );
        validate(&out).unwrap();
    }
}

#[test]
fn density_subdivision_is_bounded_shape_preserving_construction() {
    let cage = plane();
    let faces: Vec<_> = cage.faces.keys().copied().collect();
    let p = subdivide_density(&cage, &faces, 3).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(out.faces.len(), 9);
    assert_eq!(out.vertices.len(), 16);
    assert!(out.faces.values().all(|f| f.vertices.len() == 4));
    assert!((area(&out) - 16.).abs() < 1e-5);
    assert!(subdivide_density(&cage, &faces, 33).is_err());
}

#[test]
fn multires_level_brush_preserves_cage_pins_masks_and_finer_residuals() {
    use mesh_model::character_shape::{
        CharacterShapeParams, Falloff, SculptBrush, SculptStroke, VertexMaskGroup,
    };
    let cage = plane();
    let mut hierarchy = MultiresHierarchy::new(cage.clone(), 2).unwrap();
    let level = evaluate_subdivision(&cage, 1).unwrap().mesh;
    let seed = *level
        .vertices
        .iter()
        .find(|(_, p)| **p == [0.; 3])
        .unwrap()
        .0;
    let pin = *level.vertices.keys().find(|v| **v != seed).unwrap();
    let masked = *level
        .vertices
        .keys()
        .find(|v| **v != seed && **v != pin)
        .unwrap();
    hierarchy.set_detail(2, seed, [0., 0., 0.025]).unwrap();
    let fine = hierarchy.detail[0].clone();
    let out = hierarchy
        .sculpt_level(
            1,
            &level.vertices.keys().copied().collect::<Vec<_>>(),
            &[seed],
            &[pin],
            &[VertexMaskGroup {
                vertices: vec![masked],
                weight: 0.,
            }],
            &CharacterShapeParams::Sculpt {
                strokes: vec![SculptStroke {
                    seed_index: 0,
                    radius: 5.,
                    strength: 1.,
                    falloff: Falloff::Constant,
                    brush: SculptBrush::Grab {
                        offset: [0., 0., 0.1],
                    },
                }],
                symmetry: None,
            },
        )
        .unwrap();
    assert_eq!(out.cage, cage);
    assert_eq!(hierarchy.detail, vec![fine.clone()]);
    assert!(out.detail.contains(&fine));
    assert!(
        out.detail
            .iter()
            .any(|d| d.level == 1 && d.vertex == seed && (d.displacement[2] - 0.1).abs() < 1e-6)
    );
    assert!(
        !out.detail
            .iter()
            .any(|d| d.level == 1 && [pin, masked].contains(&d.vertex))
    );
    out.evaluate().unwrap();
    assert!(
        hierarchy
            .sculpt_level(
                0,
                &[],
                &[],
                &[],
                &[],
                &CharacterShapeParams::Sculpt {
                    strokes: vec![],
                    symmetry: None
                }
            )
            .is_err()
    );
}

#[test]
fn multires_rejects_detail_that_cannot_move_represented_coordinates() {
    let cage = plane();
    let level = evaluate_subdivision(&cage, 1).unwrap().mesh;
    let vertex = *level
        .vertices
        .iter()
        .find(|(_, p)| p[0].abs() > 0.5)
        .unwrap()
        .0;
    let mut hierarchy = MultiresHierarchy::new(cage, 1).unwrap();
    let before = hierarchy.clone();
    assert!(hierarchy.set_detail(1, vertex, [1e-12, 0., 0.]).is_err());
    assert_eq!(hierarchy, before);
}
