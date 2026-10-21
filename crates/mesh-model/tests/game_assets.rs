use mesh_model::{
    game::{self, Edit, GameOperation, Projection, Surface},
    *,
};
fn run(m: &PolyMesh, g: GameOperation) -> PolyMesh {
    evaluate_reference(&plan(m, &Operation::Game(g)).unwrap()).unwrap()
}
fn create(s: Surface) -> PolyMesh {
    run(
        &PolyMesh::default(),
        GameOperation::Create {
            surface: s,
            origin: [0.; 3],
            material: 0,
        },
    )
}
fn edit(m: &PolyMesh, e: Edit) -> PolyMesh {
    run(
        m,
        GameOperation::Edit {
            faces: m.faces.keys().copied().collect(),
            edit: e,
        },
    )
}
fn grid() -> PolyMesh {
    create(Surface::Grid {
        size: [2.; 2],
        divisions: [2; 2],
    })
}
fn boundary(m: &PolyMesh) -> usize {
    let mut count = std::collections::BTreeMap::new();
    for f in m.faces.values() {
        for (i, j) in f.boundary_corner_pairs().unwrap() {
            let mut edge = [f.vertices[i], f.vertices[j]];
            edge.sort();
            *count.entry(edge).or_insert(0) += 1;
        }
    }
    count.values().filter(|&&n| n == 1).count()
}
#[test]
fn constructors_are_manifold_and_deterministic() {
    let surfaces = [
        Surface::Grid {
            size: [2., 3.],
            divisions: [3, 4],
        },
        Surface::SegmentedBox {
            size: [2., 3., 4.],
            divisions: [2, 3, 4],
        },
        Surface::Disc {
            radius: 2.,
            segments: 12,
        },
        Surface::Ring {
            outer_radius: 2.,
            inner_radius: 1.,
            segments: 12,
        },
        Surface::Wedge { size: [2., 3., 4.] },
        Surface::Icosphere {
            radius: 2.,
            subdivisions: 1,
        },
        Surface::Ribbon {
            points: vec![[0., 0., 0.], [1., 0., 0.], [2., 1., 0.]],
            width: 0.2,
            up: [0., 0., 1.],
        },
    ];
    for s in surfaces {
        let m = create(s.clone());
        validate(&m).unwrap();
        assert_eq!(m, create(s));
    }
    let m = create(Surface::SegmentedBox {
        size: [2.; 3],
        divisions: [2; 3],
    });
    assert_eq!(m.faces.len(), 24);
    assert_eq!(m.vertices.len(), 26);
    assert_eq!(boundary(&m), 0);
    let m = create(Surface::Icosphere {
        radius: 2.,
        subdivisions: 2,
    });
    assert_eq!(m.faces.len(), 320);
    assert_eq!(boundary(&m), 0);
    for p in m.vertices.values() {
        assert!((p.iter().map(|x| x * x).sum::<f32>().sqrt() - 2.).abs() < 1e-5);
    }
}
#[test]
fn thickness_closes_grid_and_ring_with_roles() {
    for s in [
        Surface::Grid {
            size: [2.; 2],
            divisions: [2; 2],
        },
        Surface::Ring {
            outer_radius: 2.,
            inner_radius: 1.,
            segments: 8,
        },
    ] {
        let m = create(s);
        let p = plan(
            &m,
            &Operation::Game(GameOperation::Edit {
                faces: m.faces.keys().copied().collect(),
                edit: Edit::Solidify {
                    thickness: 0.2,
                    material: 2,
                },
            }),
        )
        .unwrap();
        assert!(!p.output_roles["rim"].is_empty());
        let shell = evaluate_reference(&p).unwrap();
        assert_eq!(boundary(&shell), 0);
        assert!(shell.vertices.values().any(|p| p[2] == -0.2));
    }
}
#[test]
fn mirror_and_weld_join_only_boundaries() {
    let half = run(
        &PolyMesh::default(),
        GameOperation::Create {
            surface: Surface::Grid {
                size: [1., 2.],
                divisions: [1, 2],
            },
            origin: [0.5, 0., 0.],
            material: 0,
        },
    );
    let whole = edit(
        &half,
        Edit::MirrorWeld {
            origin: [0.; 3],
            normal: [1., 0., 0.],
            tolerance: 1e-6,
        },
    );
    assert_eq!(whole.faces.len(), 4);
    assert_eq!(whole.vertices.len(), 9);
    let mut tiny_gap = half.clone();
    for p in tiny_gap.vertices.values_mut() {
        if p[0] == 0. {
            p[0] = 1e-13;
        }
    }
    let mirror = plan(
        &tiny_gap,
        &Operation::Game(GameOperation::Edit {
            faces: tiny_gap.faces.keys().copied().collect(),
            edit: Edit::MirrorWeld {
                origin: [0.; 3],
                normal: [1., 0., 0.],
                tolerance: 0.,
            },
        }),
    )
    .unwrap();
    assert!(mirror.vertex_roles["centerline"].is_empty());
    let first = create(Surface::Grid {
        size: [1., 1.],
        divisions: [1; 2],
    });
    let both = run(
        &first,
        GameOperation::Create {
            surface: Surface::Grid {
                size: [1.; 2],
                divisions: [1; 2],
            },
            origin: [1.01, 0., 0.],
            material: 0,
        },
    );
    let welded = edit(&both, Edit::Weld { tolerance: 0.02 });
    assert_eq!(welded.vertices.len(), 6);
    assert_eq!(boundary(&welded), 6);
    assert!(
        plan(
            &grid(),
            &Operation::Game(GameOperation::Edit {
                faces: grid().faces.keys().copied().collect(),
                edit: Edit::Weld { tolerance: 2. }
            })
        )
        .is_err()
    );
}
#[test]
fn fills_open_box_and_bridges_unequal_loops() {
    let cube = create(Surface::SegmentedBox {
        size: [2.; 3],
        divisions: [1; 3],
    });
    let top = select_normal(&cube, [0., 0., 1.], 0.99).unwrap();
    let opened =
        evaluate_reference(&plan(&cube, &Operation::DeleteFaces { faces: top }).unwrap()).unwrap();
    let closed = edit(&opened, Edit::FillBoundaries { material: 4 });
    assert_eq!(boundary(&closed), 0);
    let a = create(Surface::Disc {
        radius: 1.,
        segments: 4,
    });
    let mut b = run(
        &a,
        GameOperation::Create {
            surface: Surface::Disc {
                radius: 1.,
                segments: 6,
            },
            origin: [0., 0., 2.],
            material: 1,
        },
    );
    // Reverse the bottom disc to point out of the resulting closed tube.
    for f in b.faces.values_mut().filter(|f| f.material == 0) {
        f.vertices.reverse();
        f.corner_uvs.reverse();
    }
    let ordered = |z: f32| {
        let mut ring = b
            .vertices
            .iter()
            .filter(|(_, p)| p[2] == z && p[0] * p[0] + p[1] * p[1] > 0.5)
            .map(|(&v, p)| (p[1].atan2(p[0]), v))
            .collect::<Vec<_>>();
        ring.sort_by(|a, b| a.0.total_cmp(&b.0));
        ring.into_iter().map(|(_, v)| v).collect::<Vec<_>>()
    };
    let first = ordered(0.);
    let second = ordered(2.);
    let tube = run(
        &b,
        GameOperation::BridgeLoops {
            first,
            second,
            material: 2,
        },
    );
    assert_eq!(boundary(&tube), 0);
}
#[test]
fn deformations_use_falloff_and_preserve_open_boundaries() {
    let m = grid();
    let raised = edit(
        &m,
        Edit::TransformFalloff {
            center: [0.; 3],
            radius: 1.,
            matrix: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            offset: [0., 0., 0.25],
        },
    );
    let middle = m.vertices.iter().find(|(_, p)| **p == [0.; 3]).unwrap().0;
    assert_eq!(raised.vertices[middle][2], 0.25);
    assert_eq!(boundary(&raised), 8);
    let flattened = edit(
        &raised,
        Edit::Flatten {
            origin: [0.; 3],
            normal: [0., 0., 1.],
            strength: 1.,
        },
    );
    assert!(flattened.vertices.values().all(|p| p[2] == 0.));
    let relaxed = edit(
        &raised,
        Edit::Relax {
            iterations: 1,
            strength: 1.,
            pin_boundary: true,
        },
    );
    assert_eq!(relaxed.vertices[middle][2], 0.);
    let e = Edit::Displace {
        amplitude: 0.1,
        frequency: 0.7,
        seed: 7,
        direction: [0., 0., 1.],
    };
    let displaced = edit(&m, e.clone());
    assert_eq!(displaced, edit(&m, e));
    assert_ne!(displaced.vertices, m.vertices);
    assert!(displaced.vertices.values().all(|p| p[2].abs() <= 0.1));
}
#[test]
fn uv_attributes_pack_trim_export_and_reject_loss() {
    let m = create(Surface::SegmentedBox {
        size: [2.; 3],
        divisions: [1; 3],
    });
    let m = edit(
        &m,
        Edit::ProjectUv {
            projection: Projection::Box { scale: 0.5 },
            channel: 0,
        },
    );
    let m = edit(
        &m,
        Edit::UnwrapPack {
            padding: 0.01,
            channel: 1,
        },
    );
    let m = edit(
        &m,
        Edit::SetColors {
            rgba: [0.2, 0.5, 0.7, 1.],
        },
    );
    let m = edit(
        &m,
        Edit::TrimUv {
            rect: [0.1, 0.2, 0.9, 0.8],
            channel: 0,
        },
    );
    for f in m.faces.values() {
        for uv in &f.corner_uvs {
            assert!((0.099..=0.901).contains(&uv[0]));
            assert!((0.199..=0.801).contains(&uv[1]));
        }
    }
    let bytes = game::export::glb(&m, &Default::default()).unwrap();
    assert_eq!(&bytes[..4], b"glTF");
    assert_eq!(
        u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize,
        bytes.len()
    );
    let len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let json: serde_json::Value = serde_json::from_slice(&bytes[20..20 + len]).unwrap();
    let attrs = &json["meshes"][0]["primitives"][0]["attributes"];
    for name in [
        "POSITION",
        "NORMAL",
        "TANGENT",
        "TEXCOORD_0",
        "TEXCOORD_1",
        "COLOR_0",
    ] {
        assert!(attrs[name].is_number());
    }
    let subdivided = evaluate_reference(
        &plan(
            &m,
            &Operation::Subdivide {
                faces: m.faces.keys().copied().collect(),
            },
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(
        subdivided.game_attributes.colors.len(),
        subdivided.faces.len()
    );
    assert_eq!(subdivided.game_attributes.uv1.len(), subdivided.faces.len());
    assert_eq!(
        serde_json::from_str::<PolyMesh>(&serde_json::to_string(&m).unwrap()).unwrap(),
        m
    );
    for tri in game::export::tangents(&m).unwrap() {
        for t in tri {
            assert!((t[..3].iter().map(|x| x * x).sum::<f32>() - 1.).abs() < 1e-5);
            assert!(t[3].abs() == 1.);
        }
    }
}
#[test]
fn simplification_and_colliders_are_measurable() {
    let m = create(Surface::Icosphere {
        radius: 1.,
        subdivisions: 1,
    });
    let lod = game::derived::simplify(&m, 60, 0.5).unwrap();
    assert!(lod.collapsed_edges > 0, "{:?}", lod);
    assert_eq!(lod.actual_triangles, 60);
    assert!(lod.target_reached);
    validate(&lod.mesh).unwrap();
    let frozen = game::derived::simplify(&m, 40, 0.).unwrap();
    assert!(!frozen.target_reached);
    assert_eq!(frozen.collapsed_edges, 0);
    let boxes = game::derived::collision_boxes(&grid(), 0.1).unwrap();
    assert_eq!(boxes.len(), 1);
    assert_eq!(boundary(&boxes[0]), 0);
    let z = boxes[0]
        .vertices
        .values()
        .map(|p| p[2])
        .fold(f32::NEG_INFINITY, f32::max);
    assert_eq!(z, 0.05);
}
#[test]
fn invalid_inputs_reject_without_mutating_source() {
    let m = grid();
    let before = m.clone();
    for e in [
        Edit::Solidify {
            thickness: -1.,
            material: 0,
        },
        Edit::Relax {
            iterations: 999,
            strength: 0.5,
            pin_boundary: true,
        },
        Edit::UnwrapPack {
            padding: 0.249,
            channel: 7,
        },
        Edit::SetColors { rgba: [2.; 4] },
        Edit::Flatten {
            origin: [0.; 3],
            normal: [0.; 3],
            strength: 0.5,
        },
    ] {
        assert!(
            plan(
                &m,
                &Operation::Game(GameOperation::Edit {
                    faces: m.faces.keys().copied().collect(),
                    edit: e
                })
            )
            .is_err()
        );
        assert_eq!(m, before);
    }
}

#[test]
fn lod_preserves_secondary_uvs_colors_and_pins_seams() {
    let source = create(Surface::Icosphere {
        radius: 1.,
        subdivisions: 1,
    });
    let source = edit(
        &source,
        Edit::ProjectUv {
            projection: Projection::Planar {
                origin: [0.; 3],
                u: [1., 0., 0.],
                v: [0., 1., 0.],
            },
            channel: 1,
        },
    );
    let source = edit(
        &source,
        Edit::SetColors {
            rgba: [0.2, 0.4, 0.6, 1.],
        },
    );
    let lod = game::derived::simplify(&source, 60, 0.5).unwrap();
    assert_eq!(lod.actual_triangles, 60);
    assert_eq!(lod.mesh.game_attributes.uv1.len(), lod.mesh.faces.len());
    assert_eq!(lod.mesh.game_attributes.colors.len(), lod.mesh.faces.len());
    for (&id, f) in &lod.mesh.faces {
        for (i, v) in f.vertices.iter().enumerate() {
            let p = lod.mesh.vertices[v];
            let uv = lod.mesh.game_attributes.uv1[&id][i];
            assert!((uv[0] - p[0]).abs() < 1e-6);
            assert!((uv[1] - p[1]).abs() < 1e-6);
            assert_eq!(lod.mesh.game_attributes.colors[&id][i], [0.2, 0.4, 0.6, 1.]);
        }
    }
    let mut protected = source.clone();
    for e in protected.edges.values_mut() {
        e.seam = true;
    }
    let frozen = game::derived::simplify(&protected, 60, 0.5).unwrap();
    assert_eq!(frozen.collapsed_edges, 0);
    assert_eq!(frozen.mesh, protected);
}
#[test]
fn packing_preserves_continuous_island_and_untouched_geometry() {
    let first = grid();
    let appended = plan(
        &first,
        &Operation::Game(GameOperation::Create {
            surface: Surface::Grid {
                size: [1.; 2],
                divisions: [1; 2],
            },
            origin: [5., 0., 0.],
            material: 1,
        }),
    )
    .unwrap();
    assert_eq!(appended.vertex_roles["border"].len(), 4);
    assert_eq!(appended.edge_roles["boundary"].len(), 4);
    assert!(
        appended.vertex_roles["border"]
            .iter()
            .all(|v| !first.vertices.contains_key(v))
    );
    let m = run(
        &first,
        GameOperation::Create {
            surface: Surface::Grid {
                size: [1.; 2],
                divisions: [1; 2],
            },
            origin: [5., 0., 0.],
            material: 1,
        },
    );
    let selection = first.faces.keys().copied().collect();
    let result = run(
        &m,
        GameOperation::Edit {
            faces: selection,
            edit: Edit::PackUv {
                padding: 0.05,
                channel: 0,
            },
        },
    );
    for (&id, f) in &m.faces {
        if !first.faces.contains_key(&id) {
            assert_eq!(&result.faces[&id], f);
        }
    }
    let corners = result
        .faces
        .iter()
        .filter(|(id, _)| first.faces.contains_key(id))
        .flat_map(|(_, f)| f.vertices.iter().zip(&f.corner_uvs))
        .collect::<Vec<_>>();
    for (a, u) in &corners {
        for (b, v) in &corners {
            if a == b {
                assert_eq!(u, v);
            }
        }
    }
    assert_eq!(result.vertices, m.vertices);
}
#[test]
fn cylinders_projection_and_solidify_metadata_are_explicit() {
    let m = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Cylinder {
                radius: 2.,
                height: 3.,
                segments: 8,
            }),
        )
        .unwrap(),
    )
    .unwrap();
    let side = m
        .faces
        .iter()
        .filter(|(_, f)| f.vertices.len() == 4)
        .map(|(&id, _)| id)
        .collect();
    let projected = run(
        &m,
        GameOperation::Edit {
            faces: side,
            edit: Edit::ProjectUv {
                projection: Projection::Cylindrical {
                    origin: [0.; 3],
                    radius: 2.,
                    height: 3.,
                },
                channel: 0,
            },
        },
    );
    for f in projected.faces.values().filter(|f| f.vertices.len() == 4) {
        let min = f
            .corner_uvs
            .iter()
            .map(|u| u[0])
            .fold(f32::INFINITY, f32::min);
        let max = f
            .corner_uvs
            .iter()
            .map(|u| u[0])
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(max - min < 2.);
    }
    let mut m = grid();
    let edge = *m.edges.keys().next().unwrap();
    m.edges.get_mut(&edge).unwrap().crease = 0.75;
    let shell = edit(
        &m,
        Edit::Solidify {
            thickness: 0.1,
            material: 0,
        },
    );
    assert_eq!(shell.edges.values().filter(|e| e.crease == 0.75).count(), 2);
}

#[test]
fn atomic_stitch_accepts_coincident_boundaries_without_attribute_loss() {
    let left = create(Surface::Grid {
        size: [1.; 2],
        divisions: [1; 2],
    });
    let left = edit(
        &left,
        Edit::SetColors {
            rgba: [1., 0., 0., 1.],
        },
    );
    let right = run(
        &PolyMesh::default(),
        GameOperation::Create {
            surface: Surface::Grid {
                size: [1.; 2],
                divisions: [1; 2],
            },
            origin: [1., 0., 0.],
            material: 2,
        },
    );
    let right = edit(
        &right,
        Edit::SetColors {
            rgba: [0., 0., 1., 1.],
        },
    );
    let result = run(
        &left,
        GameOperation::StitchMesh {
            operand: Box::new(right),
            tolerance: 0.,
        },
    );
    assert_eq!(result.vertices.len(), 6);
    assert_eq!(result.faces.len(), 2);
    assert_eq!(result.game_attributes.colors.len(), 2);
    assert_eq!(boundary(&result), 6);
    assert!(result.edges.values().any(|e| e.seam));
    // Stitch must not weld two pre-existing source components just because their
    // gap is smaller than the requested operand-join tolerance.
    let source = create(Surface::Grid {
        size: [1.; 2],
        divisions: [1; 2],
    });
    let source = run(
        &source,
        GameOperation::Create {
            surface: Surface::Grid {
                size: [1.; 2],
                divisions: [1; 2],
            },
            origin: [1.01, 0., 0.],
            material: 4,
        },
    );
    let operand = run(
        &PolyMesh::default(),
        GameOperation::Create {
            surface: Surface::Grid {
                size: [1.; 2],
                divisions: [1; 2],
            },
            origin: [-1., 0., 0.],
            material: 5,
        },
    );
    let joined = run(
        &source,
        GameOperation::StitchMesh {
            operand: Box::new(operand),
            tolerance: 0.02,
        },
    );
    assert_eq!(joined.vertices.len(), 10);
    for (&id, f) in &source.faces {
        assert_eq!(&joined.faces[&id], f);
    }
}
