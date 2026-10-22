use mesh_model::{
    game::{GameOperation, Surface},
    surface_region::{self, Spec},
    *,
};
fn fixture() -> (PolyMesh, Vec<FaceId>) {
    let mut m = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Game(GameOperation::Create {
                surface: Surface::Grid {
                    size: [4., 4.],
                    divisions: [4, 4],
                },
                origin: [0.; 3],
                material: 0,
            }),
        )
        .unwrap(),
    )
    .unwrap();
    for p in m.vertices.values_mut() {
        p[2] = 0.08 * p[0] * p[0] + 0.04 * p[1] * p[1];
    }
    for (i, (&id, f)) in m.faces.iter_mut().enumerate() {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        f.material = (i % 3) as u32;
        f.shading = if i % 2 == 0 {
            FaceShading::Smooth
        } else {
            FaceShading::Flat
        };
        for uv in &mut f.corner_uvs {
            uv[0] += i as f32;
        }
        m.game_attributes.uv1.insert(
            id,
            (0..4)
                .map(|c| [i as f32 + 0.1 * c as f32, 0.2 * c as f32])
                .collect(),
        );
        m.game_attributes
            .colors
            .insert(id, (0..4).map(|c| [0.1 * c as f32, 0.2, 0.3, 1.]).collect());
    }
    for e in m.edges.values_mut() {
        e.seam = true;
        e.crease = 0.4;
    }
    let ids = m
        .faces
        .iter()
        .filter_map(|(&id, f)| {
            let x = f.vertices.iter().map(|v| m.vertices[v][0]).sum::<f32>() / 4.;
            let y = f.vertices.iter().map(|v| m.vertices[v][1]).sum::<f32>() / 4.;
            (x.abs() < 1. && y.abs() < 1.).then_some(id)
        })
        .collect();
    validate(&m).unwrap();
    (m, ids)
}
#[test]
fn curved_shared_patch_retains_caps_charts_protected_edges_and_border_ancestry() {
    let (m, ids) = fixture();
    let before = m.clone();
    let out = surface_region::build(
        &m,
        &ids,
        &Spec {
            inset: 0.1,
            depth: 0.08,
        },
    )
    .unwrap();
    assert_eq!(m, before);
    validate(&out.mesh).unwrap();
    assert_eq!(out.roles["cap"], ids);
    assert_eq!(out.roles["border"].len(), 8);
    for (&id, old) in &m.faces {
        let f = &out.mesh.faces[&id];
        assert_eq!(f.corner_uvs, old.corner_uvs);
        assert_eq!(f.material, old.material);
        assert_eq!(f.shading, old.shading);
        assert_eq!(f.quad_diagonal, old.quad_diagonal);
        assert_eq!(
            out.mesh.game_attributes.uv1[&id],
            m.game_attributes.uv1[&id]
        );
        assert_eq!(
            out.mesh.game_attributes.colors[&id],
            m.game_attributes.colors[&id]
        );
        if ids.contains(&id) {
            assert_ne!(f.vertices, old.vertices);
            assert_eq!(out.provenance[&id], vec![id]);
        } else {
            assert_eq!(f, old);
        }
    }
    for &id in &out.roles["border"] {
        let owner = out.provenance[&id][0];
        let f = &out.mesh.faces[&id];
        let old = &m.faces[&owner];
        assert_eq!(f.material, old.material);
        assert_eq!(f.shading, old.shading);
        assert!(out.mesh.game_attributes.uv1.contains_key(&id));
        assert!(f.corner_uvs[1][0] > 0. && f.corner_uvs[2][1] > 0.);
        let c = &out.mesh.game_attributes.colors[&id];
        assert_eq!(c[0], c[3]);
        assert_eq!(c[1], c[2]);
        assert!(
            out.mesh
                .edges
                .values()
                .filter(
                    |e| f.vertices.contains(&e.vertices[0]) && f.vertices.contains(&e.vertices[1])
                )
                .all(|e| e.seam)
        );
    }
    assert!(
        out.mesh
            .edges
            .values()
            .filter(|e| e.crease > 0.)
            .all(|e| e.crease == 0.4)
    );
    assert!(
        out.recipes
            .values()
            .all(|r| out.mesh.vertices[&r.vertex] == r.offset)
    );
    let mut reversed = ids.clone();
    reversed.reverse();
    let again = surface_region::build(
        &m,
        &reversed,
        &Spec {
            inset: 0.1,
            depth: 0.08,
        },
    )
    .unwrap();
    assert_eq!(out.mesh, again.mesh);
    assert_eq!(out.roles, again.roles);
}
#[test]
fn inset_and_signed_extrusion_keep_one_connected_boundary_and_optional_presence() {
    let (mut m, ids) = fixture();
    let owner = ids[0];
    m.game_attributes.uv1.remove(&owner);
    m.game_attributes.colors.remove(&owner);
    for spec in [
        Spec {
            inset: 0.08,
            depth: 0.,
        },
        Spec {
            inset: 0.,
            depth: 0.08,
        },
        Spec {
            inset: 0.,
            depth: -0.08,
        },
        Spec {
            inset: 0.06,
            depth: -0.08,
        },
    ] {
        let out = surface_region::build(&m, &ids, &spec).unwrap();
        validate(&out.mesh).unwrap();
        for &id in &out.roles["border"] {
            let parent = out.provenance[&id][0];
            assert_eq!(
                out.mesh.game_attributes.uv1.contains_key(&id),
                m.game_attributes.uv1.contains_key(&parent)
            );
            assert_eq!(
                out.mesh.game_attributes.colors.contains_key(&id),
                m.game_attributes.colors.contains_key(&parent)
            );
        }
        if spec.depth == 0. {
            let center = m
                .vertices
                .iter()
                .find(|(_, p)| p[0] == 0. && p[1] == 0.)
                .unwrap()
                .0;
            assert_eq!(out.mesh.vertices[center], m.vertices[center]);
        }
    }
}
#[test]
fn invalid_bounds_closed_disconnected_and_holed_selections_are_atomic() {
    let (m, ids) = fixture();
    let before = m.clone();
    for spec in [
        Spec {
            inset: 0.,
            depth: 0.,
        },
        Spec {
            inset: -0.1,
            depth: 0.,
        },
        Spec {
            inset: f32::NAN,
            depth: 0.,
        },
        Spec {
            inset: 0.3,
            depth: 0.,
        },
        Spec {
            inset: 0.,
            depth: 0.3,
        },
    ] {
        assert!(surface_region::build(&m, &ids, &spec).is_err());
        assert_eq!(m, before);
    }
    for selected in [
        vec![],
        vec![ids[0], ids[0]],
        vec![FaceId(999999)],
        vec![
            *m.faces.first_key_value().unwrap().0,
            *m.faces.last_key_value().unwrap().0,
        ],
    ] {
        assert!(
            surface_region::build(
                &m,
                &selected,
                &Spec {
                    inset: 0.05,
                    depth: 0.
                }
            )
            .is_err()
        );
    }
    let hole = m
        .faces
        .keys()
        .copied()
        .filter(|f| *f != ids[0])
        .collect::<Vec<_>>();
    assert!(
        surface_region::build(
            &m,
            &hole,
            &Spec {
                inset: 0.01,
                depth: 0.
            }
        )
        .is_err()
    );
    let cube = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap();
    assert!(
        surface_region::build(
            &cube,
            &cube.faces.keys().copied().collect::<Vec<_>>(),
            &Spec {
                inset: 0.,
                depth: 0.05
            }
        )
        .is_err()
    );
    assert_eq!(m, before);
}
#[test]
fn thin_patch_fold_and_unrelated_component_contact_are_rejected() {
    let mut m = PolyMesh {
        next_id: 8,
        ..Default::default()
    };
    for (id, p) in [(1, [0., 0., 0.]), (2, [1., 0., 0.]), (3, [2., 0.01, 0.])] {
        m.vertices.insert(VertexId(id), p);
    }
    m.faces.insert(
        FaceId(4),
        PolyFace {
            vertices: vec![VertexId(1), VertexId(2), VertexId(3)],
            corner_uvs: vec![[0., 0.], [1., 0.], [2., 1.]],
            material: 0,
            shading: FaceShading::Flat,
            quad_diagonal: None,
            hole_starts: vec![],
            hole_names: vec![],
        },
    );
    for (id, vs) in [(5, [1, 2]), (6, [2, 3]), (7, [1, 3])] {
        m.edges.insert(
            EdgeId(id),
            PolyEdge {
                vertices: vs.map(VertexId),
                seam: false,
                crease: 0.,
            },
        );
    }
    validate(&m).unwrap();
    let before = m.clone();
    assert!(
        surface_region::build(
            &m,
            &[FaceId(4)],
            &Spec {
                inset: 0.1,
                depth: 0.
            }
        )
        .is_err()
    );
    assert_eq!(m, before);
    let (m, ids) = fixture();
    let m = evaluate_reference(
        &plan(
            &m,
            &Operation::Game(GameOperation::Create {
                surface: Surface::Grid {
                    size: [1., 1.],
                    divisions: [1, 1],
                },
                origin: [0., 0., 0.105],
                material: 9,
            }),
        )
        .unwrap(),
    )
    .unwrap();
    validate(&m).unwrap();
    let before = m.clone();
    assert!(
        surface_region::build(
            &m,
            &ids,
            &Spec {
                inset: 0.,
                depth: 0.08
            }
        )
        .is_err()
    );
    assert_eq!(m, before);
}
#[test]
fn public_operation_materializes_the_complete_attributed_result_and_roles() {
    let (m, ids) = fixture();
    let spec = Spec {
        inset: 0.07,
        depth: -0.06,
    };
    let direct = surface_region::build(&m, &ids, &spec).unwrap();
    let p = plan(
        &m,
        &Operation::SurfaceRegion {
            faces: ids.clone(),
            spec,
        },
    )
    .unwrap();
    assert_eq!(p.output_roles, direct.roles);
    for id in &ids {
        assert_eq!(p.provenance[id], vec![*id]);
    }
    assert_eq!(evaluate_reference(&p).unwrap(), direct.mesh);
}
#[test]
fn ordinary_quad_caps_keep_the_source_derived_one_three_surface() {
    let (mut m, ids) = fixture();
    for f in m.faces.values_mut() {
        f.quad_diagonal = None;
    }
    validate(&m).unwrap();
    let old = face_triangles(&m, &m.faces[&ids[0]]).unwrap();
    assert!(old.iter().all(|t| t.contains(&1) && t.contains(&3)));
    let out = surface_region::build(
        &m,
        &ids,
        &Spec {
            inset: 0.08,
            depth: 0.07,
        },
    )
    .unwrap();
    for id in ids {
        assert_eq!(
            out.mesh.faces[&id].quad_diagonal,
            Some(QuadDiagonal::OneThree)
        );
        let triangles = |mesh: &PolyMesh| {
            face_triangles(mesh, &mesh.faces[&id])
                .unwrap()
                .into_iter()
                .map(|mut t| {
                    t.sort();
                    t
                })
                .collect::<std::collections::BTreeSet<_>>()
        };
        assert_eq!(triangles(&m), triangles(&out.mesh));
    }
    validate(&out.mesh).unwrap();
}
