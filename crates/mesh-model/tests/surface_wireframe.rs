use mesh_model::*;
use std::collections::{BTreeMap, BTreeSet};

fn eval(source: &PolyMesh, op: Operation) -> PolyMesh {
    evaluate_reference(&plan(source, &op).unwrap()).unwrap()
}
fn op(m: &PolyMesh, width: f32, thickness: f32) -> Operation {
    Operation::SurfaceWireframe {
        faces: m.faces.keys().copied().collect(),
        width,
        thickness,
    }
}
fn cylinder_grid() -> PolyMesh {
    let angles = [-0.8_f64, -0.35, 0.1, 0.48, 0.9];
    let rows = [-1.1, -0.25, 0.4, 1.2];
    let mut text = String::new();
    for y in rows {
        for angle in angles {
            // Cylindrical chords, deliberately unequal facet and row lengths.
            text += &format!("v {} {} {}\n", 3. * angle.sin(), y, 3. * angle.cos());
        }
    }
    for row in 0..rows.len() - 1 {
        for col in 0..angles.len() - 1 {
            let a = row * angles.len() + col + 1;
            text += &format!(
                "f {a} {} {} {}\n",
                a + 1,
                a + 1 + angles.len(),
                a + angles.len()
            );
        }
    }
    obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh
}
fn sub(a: [f32; 3], b: [f32; 3]) -> [f64; 3] {
    std::array::from_fn(|k| f64::from(a[k]) - f64::from(b[k]))
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|k| a[k] * b[k]).sum()
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn normal(m: &PolyMesh, f: &PolyFace) -> [f64; 3] {
    let p = f.vertices.iter().map(|v| m.vertices[v]).collect::<Vec<_>>();
    let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
    n.map(|v| v / dot(n, n).sqrt())
}
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 4e-6, "{a} != {b}");
}
fn closed(m: &PolyMesh) {
    let mut edges = BTreeMap::<[VertexId; 2], Vec<(FaceId, VertexId, VertexId)>>::new();
    for (&id, f) in &m.faces {
        for (i, j) in f.boundary_corner_pairs().unwrap() {
            let [a, b] = [f.vertices[i], f.vertices[j]];
            edges
                .entry(if a < b { [a, b] } else { [b, a] })
                .or_default()
                .push((id, a, b));
        }
    }
    for es in edges.values() {
        assert_eq!(es.len(), 2);
        assert_eq!((es[0].1, es[0].2), (es[1].2, es[1].1));
    }
    let mut seen = BTreeSet::from([*m.faces.keys().next().unwrap()]);
    loop {
        let before = seen.len();
        for es in edges.values() {
            if es.iter().any(|e| seen.contains(&e.0)) {
                seen.extend(es.iter().map(|e| e.0));
            }
        }
        if before == seen.len() {
            break;
        }
    }
    assert_eq!(seen.len(), m.faces.len());
    // Euler characteristic of a solid with one tunnel per source aperture.
    assert_eq!(
        m.vertices.len() as isize - m.edges.len() as isize + m.faces.len() as isize,
        2 - 2 * 12
    );
    validate(m).unwrap();
}
#[test]
fn curved_protective_grid_has_shared_manifold_junctions_and_exact_facet_thickness() {
    let m = cylinder_grid();
    let before = m.clone();
    let p = plan(&m, &op(&m, 0.16, 0.16)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(m, before);
    assert_eq!(p.output_roles["surface_wireframe"].len(), 158);
    assert_eq!(p.output_roles["front"].len(), 48);
    assert_eq!(p.output_roles["aperture_walls"].len(), 48);
    assert_eq!(p.output_roles["outer_walls"].len(), 14);
    for (index, (&owner, f)) in m.faces.iter().enumerate() {
        let n = normal(&m, f);
        let anchor = m.vertices[&f.vertices[0]];
        for (side, sign) in [("front", 1.), ("back", -1.)] {
            for id in &p.output_roles[&format!("source_{index}.{side}")] {
                assert_eq!(p.provenance[id], vec![owner]);
                for v in &out.faces[id].vertices {
                    close(dot(sub(out.vertices[v], anchor), n), sign * 0.08);
                }
            }
        }
    }
    // The interior junction is one vertex used by all four incident face strips,
    // with eight actual face incidences on each side.
    for side in ["front", "back"] {
        let mut junctions = vec![];
        for v in &p.vertex_roles[side] {
            let count = p.output_roles[side]
                .iter()
                .filter(|id| out.faces[id].vertices.contains(v))
                .count();
            if count == 8 {
                junctions.push(v);
            }
        }
        assert_eq!(junctions.len(), 6);
    }
    closed(&out);
}
#[test]
fn mid_surface_width_and_affine_owner_attributes_are_independent_of_layer_shift() {
    let mut m = cylinder_grid();
    for (&id, f) in &mut m.faces {
        f.material = id.0 as u32;
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| [m.vertices[v][0], m.vertices[v][1]])
            .collect();
        if id.0.is_multiple_of(2) {
            m.game_attributes.uv1.insert(id, f.corner_uvs.clone());
            m.game_attributes.colors.insert(
                id,
                f.vertices
                    .iter()
                    .map(|v| {
                        [
                            m.vertices[v][0] * 0.1 + 0.5,
                            m.vertices[v][1] * 0.1 + 0.5,
                            0.25,
                            1.,
                        ]
                    })
                    .collect(),
            );
        }
    }
    for edge in m.edges.values_mut() {
        edge.seam = true;
        edge.crease = 0.375;
    }
    let p = plan(&m, &op(&m, 0.16, 0.16)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    for id in &p.edge_roles["outer_perimeter"] {
        assert!(out.edges[id].seam);
        assert_eq!(out.edges[id].crease, 0.375);
    }
    for (index, (&owner, f)) in m.faces.iter().enumerate() {
        let n = normal(&m, f);
        for (i, id) in p.output_roles[&format!("source_{index}.aperture_walls")]
            .iter()
            .enumerate()
        {
            let wall = &out.faces[id];
            let a = m.vertices[&f.vertices[i]];
            let b = m.vertices[&f.vertices[(i + 1) % 4]];
            let d = sub(b, a);
            let inward = cross(n, d.map(|v| v / dot(d, d).sqrt()));
            let count = m
                .faces
                .values()
                .filter(|q| {
                    q.vertices.contains(&f.vertices[i])
                        && q.vertices.contains(&f.vertices[(i + 1) % 4])
                })
                .count();
            for (back, front) in [(0, 3), (1, 2)] {
                let midpoint = std::array::from_fn(|k| {
                    (out.vertices[&wall.vertices[back]][k] + out.vertices[&wall.vertices[front]][k])
                        * 0.5
                });
                close(
                    dot(sub(midpoint, a), inward),
                    if count == 2 { 0.08 } else { 0.16 },
                );
                if let Some(colors) = out.game_attributes.colors.get(id) {
                    close(
                        f64::from(colors[front][0]),
                        f64::from(midpoint[0]) * 0.1 + 0.5,
                    );
                }
            }
        }
        let fronts = &p.output_roles[&format!("source_{index}.front")];
        let backs = &p.output_roles[&format!("source_{index}.back")];
        for (&front, &back) in fronts.iter().zip(backs) {
            let a = &out.faces[&front];
            let b = &out.faces[&back];
            for i in 0..4 {
                for k in 0..2 {
                    let mid = (f64::from(out.vertices[&a.vertices[i]][k])
                        + f64::from(out.vertices[&b.vertices[3 - i]][k]))
                        * 0.5;
                    close(f64::from(a.corner_uvs[i][k]), mid);
                }
            }
        }
        for id in p.output_roles["surface_wireframe"]
            .iter()
            .filter(|id| p.provenance[id] == vec![owner])
        {
            assert_eq!(out.faces[id].material, owner.0 as u32);
            assert_eq!(
                out.game_attributes.uv1.contains_key(id),
                m.game_attributes.uv1.contains_key(&owner)
            );
            assert_eq!(
                out.game_attributes.colors.contains_key(id),
                m.game_attributes.colors.contains_key(&owner)
            );
        }
    }
    closed(&out);
}
#[test]
fn planar_reduction_matches_established_grille_and_rotated_curved_grid_works() {
    let m = eval(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Plane { size: [2., 2.] }),
    );
    let m = eval(
        &m,
        Operation::SubdivideFaces {
            faces: m.faces.keys().copied().collect(),
            segments: 2,
        },
    );
    let old = eval(
        &m,
        Operation::Wireframe {
            faces: m.faces.keys().copied().collect(),
            width: 0.2,
            thickness: 0.1,
        },
    );
    let new = eval(&m, op(&m, 0.2, 0.1));
    assert_eq!(old.vertices, new.vertices);
    assert_eq!(old.faces.len(), new.faces.len());
    let m = cylinder_grid();
    let rotated = eval(
        &m,
        Operation::Transform {
            vertices: m.vertices.keys().copied().collect(),
            matrix: [[0., 0., 1.], [1., 0., 0.], [0., 1., 0.]],
            offset: [0.25, 0.5, -0.25],
        },
    );
    closed(&eval(&rotated, op(&rotated, 0.16, 0.16)));
}
#[test]
fn unsupported_fans_warped_facets_clearance_precision_and_resources_reject_atomically() {
    let m = cylinder_grid();
    let before = m.clone();
    for operation in [
        op(&m, 0., 0.1),
        op(&m, 0.1, f32::NAN),
        op(&m, 0.16, 2.),
        op(&m, 3., 0.06),
        Operation::SurfaceWireframe {
            faces: vec![*m.faces.keys().next().unwrap()],
            width: 0.1,
            thickness: 0.1,
        },
    ] {
        assert!(plan(&m, &operation).is_err());
        assert_eq!(m, before);
    }
    let mut explicit_quad = m.clone();
    explicit_quad
        .faces
        .values_mut()
        .next()
        .unwrap()
        .quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    assert!(
        plan(&explicit_quad, &op(&explicit_quad, 0.1, 0.05))
            .unwrap_err()
            .to_string()
            .contains("ordinary")
    );
    let fold=obj::import_obj("v -1 0 0\nv 0 0 0\nv -0.5 0 0.8660254\nv -1 1 0\nv 0 1 0\nv -0.5 1 0.8660254\nf 1 2 5 4\nf 2 3 6 5\n",&obj::ImportOptions::default(),1).unwrap().mesh;
    assert!(
        plan(&fold, &op(&fold, 0.1, 0.02))
            .unwrap_err()
            .to_string()
            .contains("90 degree")
    );
    let cube = eval(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [2.; 3] }),
    );
    assert!(
        plan(&cube, &op(&cube, 0.1, 0.1))
            .unwrap_err()
            .to_string()
            .contains("two distinct")
    );
    let moved = eval(
        &m,
        Operation::Transform {
            vertices: m.vertices.keys().copied().collect(),
            matrix: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            offset: [1000000., 0., 0.],
        },
    );
    assert!(plan(&moved, &op(&moved, 0.01, 0.01)).is_err());
    let mut huge = PolyMesh::default();
    for i in 0..300 {
        huge.faces.insert(
            FaceId(i + 1),
            PolyFace {
                vertices: (0..64).map(VertexId).collect(),
                corner_uvs: vec![[0.; 2]; 64],
                material: 0,
                quad_diagonal: None,
                shading: Default::default(),
                hole_starts: vec![],
                hole_names: vec![],
            },
        );
    }
    assert!(
        plan(&huge, &op(&huge, 0.1, 0.1))
            .unwrap_err()
            .to_string()
            .contains("2048 selected corners")
    );
}

#[test]
fn retained_components_are_exact_and_thickened_collision_rejects() {
    let base = cylinder_grid();
    let source = eval(
        &base,
        Operation::AppendProfile {
            profile: Profile {
                outer: ProfileShape::Rectangle {
                    center: [8., 0.],
                    size: [1., 1.],
                },
                holes: vec![],
            },
        },
    );
    let operation = Operation::SurfaceWireframe {
        faces: base.faces.keys().copied().collect(),
        width: 0.16,
        thickness: 0.16,
    };
    let out = eval(&source, operation.clone());
    for (&id, f) in source
        .faces
        .iter()
        .filter(|(id, _)| !base.faces.contains_key(id))
    {
        assert_eq!(&out.faces[&id], f);
        for v in &f.vertices {
            assert_eq!(out.vertices[v], source.vertices[v]);
        }
    }
    let obstacle = eval(
        &source,
        Operation::Transform {
            vertices: source
                .vertices
                .keys()
                .filter(|v| !base.vertices.contains_key(v))
                .copied()
                .collect(),
            matrix: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            offset: [-7.8, 0., 3.],
        },
    );
    let before = obstacle.clone();
    assert!(plan(&obstacle, &operation).is_err());
    assert_eq!(obstacle, before);
}

#[test]
fn prevalidation_budgets_and_final_feature_precision_reject() {
    let mut huge = PolyMesh::default();
    for i in 0..300 {
        huge.faces.insert(
            FaceId(i + 1),
            PolyFace {
                vertices: (0..64).map(VertexId).collect(),
                corner_uvs: vec![[0.; 2]; 64],
                material: 0,
                quad_diagonal: None,
                shading: Default::default(),
                hole_starts: vec![],
                hole_names: vec![],
            },
        );
    }
    let error = plan(
        &huge,
        &Operation::SurfaceWireframe {
            faces: vec![FaceId(1)],
            width: 0.1,
            thickness: 0.1,
        },
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("16384 triangle planning bound"), "{error}");
    let m = cylinder_grid();
    for faces in [
        vec![],
        vec![FaceId(1); 513],
        vec![*m.faces.keys().next().unwrap(); 2],
        vec![FaceId(u64::MAX)],
    ] {
        assert!(
            plan(
                &m,
                &Operation::SurfaceWireframe {
                    faces,
                    width: 0.1,
                    thickness: 0.04
                }
            )
            .is_err()
        );
    }
    let diamond = obj::import_obj(
        "v 1 0 0\nv 2 1 0\nv 1 2 0\nv 0 1 0\nf 1 2 3 4\n",
        &obj::ImportOptions::default(),
        1,
    )
    .unwrap()
    .mesh;
    let error = plan(&diamond, &op(&diamond, 0.70705, 0.1))
        .unwrap_err()
        .to_string();
    assert!(error.contains("dimension-relative"), "{error}");
}

#[test]
fn full_circumference_cylindrical_guard_is_supported() {
    let cylinder = eval(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Cylinder {
            radius: 1.,
            height: 2.,
            segments: 8,
        }),
    );
    let caps = cylinder
        .faces
        .iter()
        .filter(|(_, f)| normal(&cylinder, f)[2].abs() > 0.99)
        .map(|(&id, _)| id)
        .collect();
    let shell = eval(&cylinder, Operation::DeleteFaces { faces: caps });
    assert_eq!(shell.faces.len(), 8);
    let p = plan(&shell, &op(&shell, 0.12, 0.08)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(p.output_roles["surface_wireframe"].len(), 112);
    assert_eq!(p.output_roles["outer_walls"].len(), 16);
    assert_eq!(
        out.vertices.len() as isize - out.edges.len() as isize + out.faces.len() as isize,
        -16
    );
    validate(&out).unwrap();
}

#[test]
fn multi_cell_nearly_collapsed_apertures_reaudit_all_layers() {
    for faces in ["f 1 2 5 4\nf 2 3 6 5\n", "f 2 3 6 5\nf 1 2 5 4\n"] {
        let text = format!("v 0 0 0\nv 0.5 0 0\nv 2 0 0\nv 0 2 0\nv 0.5 2 0\nv 2 2 0\n{faces}");
        let source = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
            .unwrap()
            .mesh;
        let before = source.clone();
        assert!(
            plan(&source, &op(&source, 0.33332, 0.1))
                .unwrap_err()
                .to_string()
                .contains("dimension-relative")
        );
        assert_eq!(source, before);
    }
}
