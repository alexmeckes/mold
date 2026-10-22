use mesh_model::*;
use std::collections::BTreeSet;
fn eval(m: &PolyMesh, op: Operation) -> PolyMesh {
    evaluate_reference(&plan(m, &op).unwrap()).unwrap()
}
fn primitive(p: Primitive) -> PolyMesh {
    eval(&PolyMesh::default(), Operation::Primitive(p))
}
fn cube() -> PolyMesh {
    primitive(Primitive::Box { size: [2.; 3] })
}
fn plane() -> PolyMesh {
    primitive(Primitive::Plane { size: [2.; 2] })
}
fn params() -> region_extrude_transform::Params {
    region_extrude_transform::Params {
        offset: [0., 0., 1.],
        scale: [1., 1.],
        twist_degrees: 0.,
        segments: 2,
        pivot: [0., 0., 1.],
        tangent: [1., 0., 0.],
    }
}
fn region(m: &PolyMesh, p: region_extrude_transform::Params) -> Operation {
    Operation::ExtrudeRegionTransform {
        faces: select_normal(m, [0., 0., 1.], 0.999).unwrap(),
        params: p,
    }
}
fn volume(m: &PolyMesh) -> f64 {
    let t = triangulate(m).unwrap();
    t.mesh
        .triangles
        .iter()
        .map(|f| {
            let [a, b, c] = f.map(|i| t.mesh.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
fn area(m: &PolyMesh, ids: &[FaceId]) -> f64 {
    ids.iter()
        .map(|id| {
            let f = &m.faces[id];
            face_triangles(m, f)
                .unwrap()
                .iter()
                .map(|t| {
                    let [a, b, c] = t.map(|i| m.vertices[&f.vertices[i]].map(f64::from));
                    let u: [f64; 3] = std::array::from_fn(|k| b[k] - a[k]);
                    let v: [f64; 3] = std::array::from_fn(|k| c[k] - a[k]);
                    let w = [
                        u[1] * v[2] - u[2] * v[1],
                        u[2] * v[0] - u[0] * v[2],
                        u[0] * v[1] - u[1] * v[0],
                    ];
                    w.iter().map(|v| v * v).sum::<f64>().sqrt() / 2.
                })
                .sum::<f64>()
        })
        .sum()
}
fn author(m: &mut PolyMesh) {
    for (&id, f) in &mut m.faces {
        f.corner_uvs = f
            .vertices
            .iter()
            .enumerate()
            .map(|(i, _)| [id.0 as f32, i as f32])
            .collect();
        m.game_attributes
            .uv1
            .insert(id, f.corner_uvs.iter().map(|p| p.map(|v| v * 2.)).collect());
        m.game_attributes.colors.insert(
            id,
            (0..f.vertices.len())
                .map(|i| [i as f32 / 8., 0.25, 0.5, 1.])
                .collect(),
        );
    }
    for e in m.edges.values_mut() {
        e.crease = 0.375;
    }
}
fn pair(mut p: [VertexId; 2]) -> [VertexId; 2] {
    p.sort();
    p
}
#[test]
fn tapered_box_has_analytic_volume_and_cap_area_for_positive_and_negative_offsets() {
    let m = cube();
    for h in [1., -0.5] {
        let mut p = params();
        p.offset = [0., 0., h];
        p.scale = [0.5, 0.5];
        let p = plan(&m, &region(&m, p)).unwrap();
        let out = evaluate_reference(&p).unwrap();
        assert!(
            (volume(&out) - (8. + h as f64 * 7. / 3.)).abs() < 1e-7,
            "{}",
            volume(&out)
        );
        assert!((area(&out, &p.output_roles["cap"]) - 1.).abs() < 1e-7);
        assert_eq!(p.output_roles["sides"].len(), 8);
        assert_eq!(p.edge_roles["top"].len(), 4);
        assert!(
            p.output_roles["sides"]
                .iter()
                .all(|f| out.faces[f].quad_diagonal.is_some())
        );
        validate(&out).unwrap();
    }
}
#[test]
fn twist_and_anisotropic_scale_follow_explicit_pivot_frame_and_intermediate_rings() {
    let m = cube();
    let mut p = params();
    p.scale = [0.5, 1.5];
    p.twist_degrees = 60.;
    p.segments = 4;
    p.offset = [0.25, -0.5, 2.];
    p.pivot = [0.2, -0.3, 1.];
    p.tangent = [0., 2., 0.];
    let plan = plan(&m, &region(&m, p.clone())).unwrap();
    let out = evaluate_reference(&plan).unwrap();
    let top = select_normal(&m, [0., 0., 1.], 0.999).unwrap()[0];
    let source = m.faces[&top]
        .vertices
        .iter()
        .copied()
        .collect::<BTreeSet<_>>();
    for i in 1..=4 {
        let t = i as f64 / 4.;
        let theta = (t * 60.).to_radians();
        let expected = source
            .iter()
            .map(|v| {
                let q = m.vertices[v];
                let x = (q[1] as f64 + 0.3) * (1. - 0.5 * t);
                let y = -(q[0] as f64 - 0.2) * (1. + 0.5 * t);
                [
                    (0.2 - (x * theta.sin() + y * theta.cos()) + 0.25 * t) as f32,
                    (-0.3 + x * theta.cos() - y * theta.sin() - 0.5 * t) as f32,
                    (1. + 2. * t) as f32,
                ]
            })
            .collect::<Vec<_>>();
        for v in &plan.vertex_roles[&format!("ring_{i}")] {
            let actual = out.vertices[v];
            assert!(
                expected
                    .iter()
                    .any(|q| q.iter().zip(actual).all(|(a, b)| (*a - b).abs() < 5e-7)),
                "{actual:?} expected {expected:?}"
            );
        }
    }
    assert_eq!(plan.vertex_roles["top"].len(), 4);
}
#[test]
fn region_preserves_partitions_and_corner_attributes_and_edge_policies() {
    let m = cube();
    let top = select_normal(&m, [0., 0., 1.], 0.999).unwrap()[0];
    let f = &m.faces[&top];
    let mut m = eval(
        &m,
        Operation::FaceSplit {
            face: top,
            a: f.vertices[0],
            b: f.vertices[2],
        },
    );
    author(&mut m);
    let source = m.clone();
    let selected = select_normal(&m, [0., 0., 1.], 0.999).unwrap();
    assert_eq!(selected.len(), 2);
    let p = plan(&m, &region(&m, params())).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(source, m);
    assert_eq!(p.output_roles["cap"].len(), 2);
    for id in selected {
        let a = &m.faces[&id];
        let b = &out.faces[&id];
        assert_eq!(a.corner_uvs, b.corner_uvs);
        assert_eq!(a.material, b.material);
        assert_eq!(a.shading, b.shading);
        assert_eq!(m.game_attributes.uv1[&id], out.game_attributes.uv1[&id]);
        assert_eq!(
            m.game_attributes.colors[&id],
            out.game_attributes.colors[&id]
        );
    }
    for id in &p.output_roles["sides"] {
        let owner = p.provenance[id][0];
        let f = &out.faces[id];
        assert_eq!(out.game_attributes.uv1[id], f.corner_uvs);
        assert_eq!(
            out.game_attributes.colors[id][0],
            out.game_attributes.colors[id][3]
        );
        assert_eq!(
            out.game_attributes.colors[id][1],
            out.game_attributes.colors[id][2]
        );
        assert_eq!(f.material, m.faces[&owner].material);
    }
    assert!(
        p.edge_roles["top"]
            .iter()
            .all(|e| out.edges[e].seam && out.edges[e].crease == 0.375)
    );
    for (&id, f) in &m.faces {
        if !p.output_roles["cap"].contains(&id) {
            assert_eq!(f, &out.faces[&id]);
            assert_eq!(m.game_attributes.uv1[&id], out.game_attributes.uv1[&id]);
        }
    }
}
#[test]
fn holed_region_retains_named_bore_and_analytic_taper_volume() {
    let profile = primitive(Primitive::Profile {
        profile: Profile {
            outer: ProfileShape::Rectangle {
                center: [0.; 2],
                size: [4.; 2],
            },
            holes: vec![ProfileHole {
                name: "bore".into(),
                shape: ProfileShape::Rectangle {
                    center: [0.; 2],
                    size: [2.; 2],
                },
            }],
        },
    });
    let source = eval(
        &profile,
        Operation::ExtrudeProfile {
            face: *profile.faces.keys().next().unwrap(),
            height: 1.,
        },
    );
    let mut p = params();
    p.scale = [1.25, 1.25];
    p.segments = 3;
    let plan = plan(&source, &region(&source, p)).unwrap();
    let out = evaluate_reference(&plan).unwrap();
    assert_eq!(plan.output_roles["hole_walls.bore"].len(), 12);
    let cap = &out.faces[&plan.output_roles["cap"][0]];
    assert_eq!(cap.hole_names, ["bore"]);
    assert_eq!(cap.hole_starts, [4]);
    assert!((volume(&out) - (12. + 12. * (1. + 1.25 + 1.25 * 1.25) / 3.)).abs() < 2e-6);
    let index = spatial::SpatialIndex::new(&out).unwrap();
    assert!(
        index
            .ray_cast([0., 0., 3.], [0., 0., -1.])
            .unwrap()
            .is_none()
    );
}
#[test]
fn boundary_chain_and_closed_loop_follow_face_winding_not_selection_order() {
    let mut m = plane();
    author(&mut m);
    let face = *m.faces.keys().next().unwrap();
    let f = &m.faces[&face];
    let ids = (0..4)
        .map(|i| {
            m.edges
                .iter()
                .find_map(|(&id, e)| {
                    (pair(e.vertices) == pair([f.vertices[i], f.vertices[(i + 1) % 4]]))
                        .then_some(id)
                })
                .unwrap()
        })
        .collect::<Vec<_>>();
    for selected in [vec![ids[0]], vec![ids[0], ids[1]], ids.clone()] {
        let mut reversed = selected.clone();
        reversed.reverse();
        let op = |edges| Operation::ExtrudeEdges {
            edges,
            offset: [0., 0., 1.],
            segments: 3,
        };
        let p = plan(&m, &op(selected.clone())).unwrap();
        let q = plan(&m, &op(reversed)).unwrap();
        let out = evaluate_reference(&p).unwrap();
        assert_eq!(p.topology, q.topology);
        assert_eq!(p.output_roles["sides"].len(), selected.len() * 3);
        assert!((area(&out, &p.output_roles["sides"]) - selected.len() as f64 * 2.).abs() < 1e-7);
        assert_eq!(p.edge_roles["root"].len(), selected.len());
        assert_eq!(p.edge_roles["top"].len(), selected.len());
        assert_eq!(out.faces[&face], m.faces[&face]);
        for id in &p.output_roles["sides"] {
            assert_eq!(out.game_attributes.uv1[id], out.faces[id].corner_uvs);
            assert!(out.game_attributes.colors.contains_key(id));
        }
    }
    assert!(
        plan(
            &m,
            &Operation::ExtrudeEdges {
                edges: vec![ids[0], ids[2]],
                offset: [0., 0., 1.],
                segments: 1
            }
        )
        .is_err()
    );
    assert!(
        plan(
            &m,
            &Operation::ExtrudeEdges {
                edges: vec![ids[0], ids[0]],
                offset: [0., 0., 1.],
                segments: 1
            }
        )
        .is_err()
    );
}
#[test]
fn invalid_inputs_and_colliding_candidates_do_not_mutate_sources() {
    let m = cube();
    let source = m.clone();
    for change in 0..9 {
        let mut p = params();
        match change {
            0 => p.scale = [0., 1.],
            1 => p.offset = [0., 0., 0.],
            2 => p.offset = [0., 0., -3.],
            3 => p.segments = 0,
            4 => p.segments = 65,
            5 => p.twist_degrees = 180.,
            6 => p.tangent = [0., 0., 1.],
            7 => p.pivot = [f32::NAN, 0., 0.],
            _ => p.offset = [f32::INFINITY, 0., 0.],
        }
        assert!(plan(&m, &region(&m, p)).is_err(), "case {change}");
        assert_eq!(m, source);
    }
    let edge = *m.edges.keys().next().unwrap();
    assert!(
        plan(
            &m,
            &Operation::ExtrudeEdges {
                edges: vec![edge],
                offset: [0., 0., 1.],
                segments: 1
            }
        )
        .is_err()
    );
    let m = plane();
    let edge = *m.edges.keys().next().unwrap();
    let e = m.edges[&edge].vertices;
    let a = m.vertices[&e[0]];
    let b = m.vertices[&e[1]];
    let offset = std::array::from_fn(|k| b[k] - a[k]);
    assert!(
        plan(
            &m,
            &Operation::ExtrudeEdges {
                edges: vec![edge],
                offset,
                segments: 1
            }
        )
        .is_err()
    );
}
#[test]
fn boundary_in_plane_outward_extension_has_correct_area_and_overlap_rejects() {
    let m = plane();
    let edge = m
        .edges
        .iter()
        .find_map(|(&id, e)| {
            e.vertices
                .iter()
                .all(|v| m.vertices[v][1] == -1.)
                .then_some(id)
        })
        .unwrap();
    let op = |y| Operation::ExtrudeEdges {
        edges: vec![edge],
        offset: [0., y, 0.],
        segments: 2,
    };
    let p = plan(&m, &op(-1.)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert!((area(&out, &p.output_roles["sides"]) - 2.).abs() < 1e-7);
    assert!(plan(&m, &op(1.)).is_err());
}
#[test]
fn represented_precision_and_generated_work_are_bounded() {
    let m = plane();
    let edge = *m.edges.keys().next().unwrap();
    assert!(
        plan(
            &m,
            &Operation::ExtrudeEdges {
                edges: vec![edge],
                offset: [0., 0., 1e-10],
                segments: 64
            }
        )
        .is_err()
    );
    let m = cube();
    let mut p = params();
    p.offset = [0., 0., 1e-10];
    assert!(plan(&m, &region(&m, p)).is_err());
}

#[test]
fn unrelated_disconnected_components_keep_ids_positions_and_attributes() {
    for boundary in [false, true] {
        let initial = if boundary { plane() } else { cube() };
        let faces = select_normal(&initial, [0., 0., 1.], 0.999).unwrap();
        let edges = initial.edges.keys().copied().collect();
        let mut source = eval(
            &initial,
            Operation::AppendProfile {
                profile: Profile {
                    outer: ProfileShape::Rectangle {
                        center: [7., 8.],
                        size: [1., 1.],
                    },
                    holes: vec![],
                },
            },
        );
        author(&mut source);
        let remote_faces = source
            .faces
            .keys()
            .filter(|id| !initial.faces.contains_key(id))
            .copied()
            .collect::<Vec<_>>();
        let operation = if boundary {
            Operation::ExtrudeEdges {
                edges,
                offset: [0., 0., 1.],
                segments: 2,
            }
        } else {
            Operation::ExtrudeRegionTransform {
                faces,
                params: params(),
            }
        };
        let output = eval(&source, operation);
        for id in remote_faces {
            let face = &source.faces[&id];
            assert_eq!(face, &output.faces[&id]);
            assert_eq!(
                source.game_attributes.uv1[&id],
                output.game_attributes.uv1[&id]
            );
            assert_eq!(
                source.game_attributes.colors[&id],
                output.game_attributes.colors[&id]
            );
            for vertex in &face.vertices {
                assert_eq!(source.vertices[vertex], output.vertices[vertex]);
            }
            for (id, edge) in &source.edges {
                if edge.vertices.iter().all(|v| face.vertices.contains(v)) {
                    assert_eq!(edge, &output.edges[id]);
                }
            }
        }
    }
}
#[test]
fn invalid_loose_vertex_sources_are_rejected_without_mutation() {
    let mut source = cube();
    let faces = select_normal(&source, [0., 0., 1.], 0.999).unwrap();
    let loose = VertexId(source.next_id);
    source.next_id += 1;
    source.vertices.insert(loose, [7., 8., 9.]);
    let before = source.clone();
    assert!(
        plan(
            &source,
            &Operation::ExtrudeRegionTransform {
                faces,
                params: params()
            }
        )
        .is_err()
    );
    assert_eq!(source, before);
}

#[test]
fn oversized_source_triangle_budget_rejects_before_geometry_validation() {
    // A topology-only adversarial source stays below face/vertex limits but
    // would request too many derived triangles. No triangulation or spatial
    // work should run before this deterministic resource rejection.
    let mut source = PolyMesh::default();
    for i in 0..300 {
        source.faces.insert(
            FaceId(i + 1),
            PolyFace {
                quad_diagonal: None,
                shading: Default::default(),
                vertices: (0..64).map(VertexId).collect(),
                corner_uvs: vec![[0.; 2]; 64],
                material: 0,
                hole_starts: vec![],
                hole_names: vec![],
            },
        );
    }
    for operation in [
        Operation::ExtrudeEdges {
            edges: vec![EdgeId(999)],
            offset: [0., 0., 1.],
            segments: 1,
        },
        Operation::ExtrudeRegionTransform {
            faces: vec![FaceId(1)],
            params: params(),
        },
    ] {
        let error = plan(&source, &operation).unwrap_err();
        assert!(matches!(error, ModelError::Unsupported(_)), "{error}");
        assert!(error.to_string().contains("16384 triangles"), "{error}");
    }
}
