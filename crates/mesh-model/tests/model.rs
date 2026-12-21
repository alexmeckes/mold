use mesh_model::*;
fn execute(m: &PolyMesh, op: Operation) -> PolyMesh {
    evaluate_reference(&plan(m, &op).unwrap()).unwrap()
}
fn box_mesh() -> PolyMesh {
    execute(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [2.; 3] }),
    )
}
#[test]
fn complete_box_extrude_inset_loop_and_atomic_rejection() {
    let base = box_mesh();
    validate(&base).unwrap();
    assert_eq!(base.faces.len(), 6);
    let top = *base
        .faces
        .iter()
        .find(|(_, f)| f.vertices.iter().all(|v| base.vertices[v][2] == 1.))
        .unwrap()
        .0;
    let mut marked = base.clone();
    for e in marked.edges.values_mut() {
        if e.vertices.iter().all(|v| marked.vertices[v][2] == 1.) {
            e.seam = true;
            e.crease = 0.75;
        }
    }
    marked.faces.get_mut(&top).unwrap().material = 7;
    let p = plan(
        &marked,
        &Operation::Extrude {
            faces: vec![top],
            offset: [0., 0., 1.],
        },
    )
    .unwrap();
    assert_eq!(p.output_roles["cap"], vec![top]);
    assert_eq!(p.output_roles["side_faces"].len(), 4);
    assert!(
        p.faces
            .iter()
            .any(|f| matches!(f.construction, FaceConstruction::CapFromFace { .. }))
    );
    assert_eq!(
        p.faces
            .iter()
            .filter(|f| matches!(f.construction, FaceConstruction::SideFromEdge { .. }))
            .count(),
        4
    );
    let extruded = evaluate_reference(&p).unwrap();
    assert_eq!(extruded.faces[&top].material, 7);
    assert_eq!(
        extruded.faces[&top].corner_uvs,
        marked.faces[&top].corner_uvs
    );
    for v in &extruded.faces[&top].vertices {
        assert_eq!(extruded.vertices[v][2], 2.);
    }
    assert!(
        extruded
            .edges
            .values()
            .filter(|e| e.vertices.iter().all(|v| extruded.vertices[v][2] == 2.))
            .all(|e| e.seam && e.crease == 0.75)
    );
    let inset = execute(
        &extruded,
        Operation::Inset {
            face: top,
            distance: 0.25,
        },
    );
    assert_eq!(inset.faces.len(), 14);
    validate(&inset).unwrap();
    let before = inset.clone();
    assert!(
        plan(
            &inset,
            &Operation::Inset {
                face: top,
                distance: 100.
            }
        )
        .is_err()
    );
    assert_eq!(inset, before);
    assert!(inset.next_id > extruded.next_id && extruded.next_id > base.next_id);
}
#[test]
fn primitives_and_concave_polygon_triangulate_deterministically() {
    for primitive in [
        Primitive::Plane { size: [2., 3.] },
        Primitive::Cylinder {
            radius: 1.,
            height: 3.,
            segments: 8,
        },
        Primitive::Box { size: [1., 2., 3.] },
    ] {
        let m = execute(&PolyMesh::default(), Operation::Primitive(primitive));
        validate(&m).unwrap();
        assert_eq!(triangulate(&m).unwrap().mesh, triangulate(&m).unwrap().mesh);
    }
    let m = execute(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Plane { size: [2., 2.] }),
    );
    let mut concave = m.clone();
    let ids = concave.vertices.keys().copied().collect::<Vec<_>>();
    concave.vertices.insert(ids[2], [-0.5, -0.25, 0.]);
    validate(&concave).unwrap();
    assert_eq!(triangulate(&concave).unwrap().mesh.triangles.len(), 2);
    let mut invalid = m.clone();
    invalid.vertices.insert(ids[2], [-2., 0., 0.]);
    assert!(validate(&invalid).is_err());
}
#[test]
fn split_flip_delete_transform_and_collapse_are_checked() {
    let plane = execute(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Plane { size: [2., 2.] }),
    );
    let face = *plane.faces.keys().next().unwrap();
    let ring = plane.faces[&face].vertices.clone();
    let split = execute(
        &plane,
        Operation::FaceSplit {
            face,
            a: ring[0],
            b: ring[2],
        },
    );
    assert_eq!(split.faces.len(), 2);
    let diagonal = *split
        .edges
        .iter()
        .find(|(_, e)| e.vertices.contains(&ring[0]) && e.vertices.contains(&ring[2]))
        .unwrap()
        .0;
    let flipped = execute(&split, Operation::EdgeFlip { edge: diagonal });
    validate(&flipped).unwrap();
    assert!(!flipped.edges.contains_key(&diagonal));
    let mut protected = split.clone();
    protected.edges.get_mut(&diagonal).unwrap().seam = true;
    assert!(plan(&protected, &Operation::EdgeFlip { edge: diagonal }).is_err());
    let transformed = execute(
        &split,
        Operation::Transform {
            vertices: split.vertices.keys().copied().collect(),
            matrix: [[2., 0., 0.], [0., 2., 0.], [0., 0., 2.]],
            offset: [0., 0., 1.],
        },
    );
    assert!(transformed.vertices.values().all(|p| p[2] == 1.));
    let deleted = execute(
        &split,
        Operation::DeleteFaces {
            faces: split.faces.keys().copied().collect(),
        },
    );
    assert!(deleted.vertices.is_empty() && deleted.edges.is_empty());
    assert!(deleted.next_id >= split.next_id);
    let boundary = *split
        .edges
        .iter()
        .find(|(_, e)| e.vertices.contains(&ring[0]) && e.vertices.contains(&ring[1]))
        .unwrap()
        .0;
    let collapsed = execute(&split, Operation::EdgeCollapse { edge: boundary });
    validate(&collapsed).unwrap();
    assert_eq!(collapsed.faces.len(), 1);
    assert!(
        plan(
            &plane,
            &Operation::EdgeCollapse {
                edge: *plane.edges.keys().next().unwrap()
            }
        )
        .is_err()
    );
}
#[test]
fn unsupported_and_bad_attributes_never_repair_silently() {
    let m = box_mesh();
    let before = m.clone();
    assert!(
        plan(
            &m,
            &Operation::Extrude {
                faces: m.faces.keys().copied().collect(),
                offset: [0., 0., 1.]
            }
        )
        .is_err()
    );
    assert_eq!(m, before);
    let mut bad = m.clone();
    bad.faces.values_mut().next().unwrap().corner_uvs.pop();
    assert!(validate(&bad).is_err());
    let mut bad = m.clone();
    bad.next_id = 1;
    assert!(validate(&bad).is_err());
    let mut bad = m.clone();
    bad.edges.values_mut().next().unwrap().crease = f32::NAN;
    assert!(validate(&bad).is_err());
    let mut bad = m.clone();
    bad.vertices.values_mut().next().unwrap()[0] = f32::INFINITY;
    assert!(validate(&bad).is_err());
}

#[test]
fn bridge_equal_boundary_loops_and_connected_region_extrusion() {
    let lower = execute(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Plane { size: [2., 2.] }),
    );
    let lower_face = *lower.faces.keys().next().unwrap();
    let first = lower.faces[&lower_face].vertices.clone();
    let mut joined = lower.clone();
    joined
        .faces
        .get_mut(&lower_face)
        .unwrap()
        .vertices
        .reverse();
    joined
        .faces
        .get_mut(&lower_face)
        .unwrap()
        .corner_uvs
        .reverse();
    let offset = joined.next_id;
    let mut second = vec![];
    for (&v, &p) in &lower.vertices {
        let id = VertexId(v.0 + offset);
        joined.vertices.insert(id, [p[0], p[1], 1.]);
        second.push(id);
    }
    for (&f, sf) in &lower.faces {
        joined.faces.insert(
            FaceId(f.0 + offset),
            PolyFace {
                quad_diagonal: None,
                shading: Default::default(),
                vertices: sf.vertices.iter().map(|v| VertexId(v.0 + offset)).collect(),
                ..sf.clone()
            },
        );
    }
    for (&id, e) in &lower.edges {
        joined.edges.insert(
            EdgeId(id.0 + offset),
            PolyEdge {
                vertices: e.vertices.map(|v| VertexId(v.0 + offset)),
                ..e.clone()
            },
        );
    }
    joined.next_id = lower.next_id + offset;
    validate(&joined).unwrap();
    let bridged = execute(
        &joined,
        Operation::Bridge {
            first: first.clone(),
            second: second.clone(),
            material: 3,
        },
    );
    assert_eq!(bridged.faces.len(), 6);
    validate(&bridged).unwrap();
    let split = execute(
        &lower,
        Operation::FaceSplit {
            face: lower_face,
            a: first[0],
            b: first[2],
        },
    );
    let region = plan(
        &split,
        &Operation::Extrude {
            faces: split.faces.keys().copied().collect(),
            offset: [0., 0., 1.],
        },
    )
    .unwrap();
    assert_eq!(region.output_roles["cap"].len(), 2);
    assert_eq!(region.output_roles["side_faces"].len(), 4);
    assert_eq!(region.edge_roles["boundary"].len(), 4);
    validate(&evaluate_reference(&region).unwrap()).unwrap();
    assert!(
        plan(
            &joined,
            &Operation::Bridge {
                first,
                second: second[..3].to_vec(),
                material: 0
            }
        )
        .is_err()
    );
}

#[test]
fn translated_concave_faces_and_oversized_inset_remain_checked() {
    let plane = execute(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Plane { size: [2., 2.] }),
    );
    let ids = plane.vertices.keys().copied().collect::<Vec<_>>();
    let face = *plane.faces.keys().next().unwrap();
    let mut concave = plane.clone();
    concave.vertices.insert(ids[2], [-0.5, -0.25, 0.]);
    let base_triangles = triangulate(&concave).unwrap().mesh.triangles;
    for shift in [1000., 1_000_000.] {
        let mut translated = concave.clone();
        for p in translated.vertices.values_mut() {
            p[0] += shift;
            p[1] += shift;
            p[2] += shift;
        }
        validate(&translated).unwrap();
        assert_eq!(
            triangulate(&translated).unwrap().mesh.triangles,
            base_triangles
        );
    }
    assert!(
        plan(
            &concave,
            &Operation::Inset {
                face,
                distance: 0.1
            }
        )
        .is_err()
    );
    for distance in [1., 1.5, 100.] {
        assert!(plan(&plane, &Operation::Inset { face, distance }).is_err());
    }
    assert!(
        plan(
            &concave,
            &Operation::FaceSplit {
                face,
                a: ids[1],
                b: ids[3]
            }
        )
        .is_err()
    );
    let extrude = plan(
        &plane,
        &Operation::Extrude {
            faces: vec![face],
            offset: [0., 0., 1.],
        },
    )
    .unwrap();
    assert_eq!(extrude.provenance[&face], vec![face]);
    for side in &extrude.output_roles["side_faces"] {
        assert_eq!(extrude.provenance[side], vec![face]);
    }
    assert!(
        extrude
            .provenance
            .keys()
            .all(|f| extrude.topology.faces.contains_key(f))
    );
}
#[test]
fn serialized_operation_and_plan_reject_unknown_fields() {
    let op = Operation::Primitive(Primitive::Box { size: [2.; 3] });
    let mut value = serde_json::to_value(&op).unwrap();
    value
        .as_object_mut()
        .unwrap()
        .insert("surprise".into(), serde_json::json!(1));
    assert!(serde_json::from_value::<Operation>(value).is_err());
    let plan = plan(&PolyMesh::default(), &op).unwrap();
    let mut value = serde_json::to_value(&plan).unwrap();
    value
        .as_object_mut()
        .unwrap()
        .insert("surprise".into(), serde_json::json!(1));
    assert!(serde_json::from_value::<OperationPlan>(value).is_err());
    let mut primitive = serde_json::to_value(Primitive::Box { size: [2.; 3] }).unwrap();
    primitive
        .as_object_mut()
        .unwrap()
        .insert("surprise".into(), serde_json::json!(1));
    assert!(serde_json::from_value::<Primitive>(primitive).is_err());
}

#[test]
fn forged_plans_never_fall_back_to_template_geometry() {
    let valid = plan(
        &PolyMesh::default(),
        &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
    )
    .unwrap();
    for kind in 0..10 {
        let mut p = valid.clone();
        match kind {
            0 => p.positions.clear(),
            1 => {
                p.positions.pop();
            }
            2 => p.positions.push(p.positions[0].clone()),
            3 => p.faces.clear(),
            4 => {
                p.faces.pop();
            }
            5 => p.faces.push(p.faces[0].clone()),
            6 => p.positions[0].offset[0] = f32::NAN,
            7 => p.positions[0].terms.push(PositionTerm {
                source: VertexId(99999),
                weight: 0.,
            }),
            8 => p.faces[0].material = 99,
            _ => {
                p.faces[0].corners[0] = CornerRecipe::Explicit {
                    vertex: p.topology.faces[&p.faces[0].face].vertices[1],
                    uv: [0.; 2],
                }
            }
        }
        assert!(evaluate_reference(&p).is_err(), "forgery {kind}");
    }
    let mesh = evaluate_reference(&valid).unwrap();
    let top = *mesh
        .faces
        .iter()
        .find(|(_, f)| f.vertices.iter().all(|v| mesh.vertices[v][2] == 1.))
        .unwrap()
        .0;
    let mut extrusion = plan(
        &mesh,
        &Operation::Extrude {
            faces: vec![top],
            offset: [0., 0., 1.],
        },
    )
    .unwrap();
    let cap = extrusion
        .faces
        .iter_mut()
        .find(|f| matches!(f.construction, FaceConstruction::CapFromFace { .. }))
        .unwrap();
    if let FaceConstruction::CapFromFace { vertices, .. } = &mut cap.construction {
        vertices.swap(0, 1);
    }
    assert!(evaluate_reference(&extrusion).is_err());
}
#[test]
fn collapsing_unprotected_edge_cannot_destroy_adjacent_protected_edge() {
    let plane = execute(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Plane { size: [2.; 2] }),
    );
    let face = *plane.faces.keys().next().unwrap();
    let ring = plane.faces[&face].vertices.clone();
    let mut split = execute(
        &plane,
        Operation::FaceSplit {
            face,
            a: ring[0],
            b: ring[2],
        },
    );
    let chosen = *split
        .edges
        .iter()
        .find(|(_, e)| e.vertices.contains(&ring[0]) && e.vertices.contains(&ring[1]))
        .unwrap()
        .0;
    let adjacent = *split
        .edges
        .iter()
        .find(|(id, e)| {
            **id != chosen
                && e.vertices
                    .iter()
                    .any(|v| split.edges[&chosen].vertices.contains(v))
        })
        .unwrap()
        .0;
    split.edges.get_mut(&adjacent).unwrap().seam = true;
    assert!(plan(&split, &Operation::EdgeCollapse { edge: chosen }).is_err());
    split.edges.get_mut(&adjacent).unwrap().seam = false;
    split.edges.get_mut(&adjacent).unwrap().crease = 0.5;
    assert!(plan(&split, &Operation::EdgeCollapse { edge: chosen }).is_err());
}
#[test]
fn edge_flip_rejects_exterior_diagonal_in_concave_patch() {
    let mut polygon = execute(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Plane { size: [2.; 2] }),
    );
    let face = *polygon.faces.keys().next().unwrap();
    let ring = polygon.faces[&face].vertices.clone();
    polygon.vertices.insert(ring[2], [-0.5, -0.25, 0.]);
    let split = execute(
        &polygon,
        Operation::FaceSplit {
            face,
            a: ring[0],
            b: ring[2],
        },
    );
    let diagonal = *split
        .edges
        .iter()
        .find(|(_, e)| e.vertices.contains(&ring[0]) && e.vertices.contains(&ring[2]))
        .unwrap()
        .0;
    assert!(plan(&split, &Operation::EdgeFlip { edge: diagonal }).is_err());
}
#[test]
fn face_split_retires_parent_and_records_two_fresh_descendants() {
    let source = execute(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Plane { size: [2.; 2] }),
    );
    let parent = *source.faces.keys().next().unwrap();
    let ring = &source.faces[&parent].vertices;
    let p = plan(
        &source,
        &Operation::FaceSplit {
            face: parent,
            a: ring[0],
            b: ring[2],
        },
    )
    .unwrap();
    let result = evaluate_reference(&p).unwrap();
    assert!(!result.faces.contains_key(&parent));
    assert_eq!(p.output_roles["faces"].len(), 2);
    for child in &p.output_roles["faces"] {
        assert!(child.0 >= source.next_id);
        assert_eq!(p.provenance[child], vec![parent]);
    }
    assert!(!p.provenance.contains_key(&parent));
}
#[test]
fn logical_normal_query_is_deterministic_and_rejects_bad_parameters() {
    let mesh = box_mesh();
    let selected = select_normal(&mesh, [0., 0., 2.], 0.999).unwrap();
    assert_eq!(selected.len(), 1);
    assert!(
        mesh.faces[&selected[0]]
            .vertices
            .iter()
            .all(|v| mesh.vertices[v][2] == 1.)
    );
    assert_eq!(
        selected,
        select_faces_by_normal(&mesh, [0., 0., 1.], 0.999).unwrap()
    );
    assert!(select_normal(&mesh, [0.; 3], 0.).is_err());
    assert!(select_normal(&mesh, [f64::NAN, 0., 1.], 0.).is_err());
    assert!(select_normal(&mesh, [0., 0., 1.], 1.1).is_err());
}
#[test]
fn conservative_collapse_rejects_surviving_triangle_inversion() {
    let mut polygon = execute(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Plane { size: [2.; 2] }),
    );
    let face = *polygon.faces.keys().next().unwrap();
    let ring = polygon.faces[&face].vertices.clone();
    for (v, p) in ring
        .iter()
        .zip([[0., 0., 0.], [4., 0., 0.], [1., 1., 0.], [1., 2., 0.]])
    {
        polygon.vertices.insert(*v, p);
    }
    let split = execute(
        &polygon,
        Operation::FaceSplit {
            face,
            a: ring[0],
            b: ring[2],
        },
    );
    let edge = *split
        .edges
        .iter()
        .find(|(_, e)| e.vertices.contains(&ring[0]) && e.vertices.contains(&ring[1]))
        .unwrap()
        .0;
    assert!(plan(&split, &Operation::EdgeCollapse { edge }).is_err());
}

#[test]
fn topology_edge_and_corner_tables_keep_ordered_rejections() {
    let source = box_mesh();
    let face_id = *source.faces.keys().next().unwrap();
    let mut mesh = source.clone();
    for edge in mesh.edges.values_mut() {
        edge.vertices.reverse();
    }
    validate_topology(&mesh).unwrap();

    // A malformed face must reject before the missing edge is inspected.
    mesh.edges.pop_first();
    let original = mesh.faces[&face_id].vertices.clone();
    for a in 0..original.len() {
        for b in a + 1..original.len() {
            let mut corners = original.clone();
            corners[b] = corners[a];
            mesh.faces.get_mut(&face_id).unwrap().vertices = corners;
            let err = validate_topology(&mesh).unwrap_err().to_string();
            assert!(err.contains("repeated polygon vertex"), "{err}");
        }
    }
    mesh.faces.get_mut(&face_id).unwrap().vertices = original;
    let err = validate_topology(&mesh).unwrap_err().to_string();
    assert!(
        err.contains("edge table does not match polygon boundaries"),
        "{err}"
    );

    let first = mesh.edges.first_key_value().unwrap().1.vertices;
    let last = *mesh.edges.last_key_value().unwrap().0;
    mesh.edges.get_mut(&last).unwrap().vertices = [first[1], first[0]];
    let err = validate_topology(&mesh).unwrap_err().to_string();
    assert!(err.contains("invalid edge metadata"), "{err}");
}

#[test]
fn public_evaluation_validates_the_supplied_recipe_source() {
    let source = box_mesh();
    let op = Operation::SetMaterial {
        faces: source.faces.keys().copied().collect(),
        material: 12,
    };
    let mut recipe = plan(&source, &op).unwrap();
    let isolated = VertexId(recipe.source.next_id);
    recipe.source.next_id += 1;
    recipe.source.vertices.insert(isolated, [3., 2., 1.]);
    let reason = validate(&recipe.source).unwrap_err().to_string();
    assert!(reason.contains("isolated vertex"), "{reason}");
    assert_eq!(evaluate_reference(&recipe).unwrap_err().to_string(), reason);
    assert_eq!(plan(&recipe.source, &op).unwrap_err().to_string(), reason);
}
