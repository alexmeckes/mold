use mesh_model::*;
fn apply(m: &PolyMesh, op: Operation) -> PolyMesh {
    evaluate_reference(&plan(m, &op).unwrap()).unwrap()
}
fn volume(m: &PolyMesh) -> f64 {
    let t = triangulate(m).unwrap();
    t.mesh
        .triangles
        .iter()
        .map(|tri| {
            let [a, b, c] = tri.map(|i| t.mesh.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
#[test]
fn enclosure_cavity_then_real_outer_edge_bevel_has_expected_volume() {
    let box_mesh = apply(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [4., 3., 2.] }),
    );
    let top = select_normal(&box_mesh, [0., 0., 1.], 0.999).unwrap()[0];
    let inset = apply(
        &box_mesh,
        Operation::Inset {
            face: top,
            distance: 0.25,
        },
    );
    let cavity = apply(
        &inset,
        Operation::Extrude {
            faces: vec![top],
            offset: [0., 0., -1.25],
        },
    );
    let edge = *cavity
        .edges
        .iter()
        .find(|(_, e)| {
            e.vertices
                .iter()
                .all(|v| cavity.vertices[v][2] == -1. && cavity.vertices[v][1] == -1.5)
        })
        .unwrap()
        .0;
    let endpoints = cavity.edges[&edge].vertices;
    let p = plan(&cavity, &Operation::Bevel { edge, width: 0.1 }).unwrap();
    assert_eq!(p.output_roles["bevel_faces"].len(), 1);
    assert_eq!(p.output_roles["modified_faces"].len(), 4);
    assert_eq!(p.vertex_roles["created"].len(), 4);
    assert!(
        p.positions
            .iter()
            .filter(|r| !p.source.vertices.contains_key(&r.vertex))
            .all(|r| r.terms.len() == 2 && r.offset == [0.; 3])
    );
    let beveled = evaluate_reference(&p).unwrap();
    assert!(!beveled.edges.contains_key(&edge));
    assert!(endpoints.iter().all(|v| !beveled.vertices.contains_key(v)));
    assert_eq!(beveled.faces.len(), cavity.faces.len() + 1);
    assert!((volume(&beveled) - (24. - 3.5 * 2.5 * 1.25 - 0.5 * 0.1 * 0.1 * 4.)).abs() < 1e-4);
    validate(&beveled).unwrap();
    assert_eq!(p.provenance[&p.output_roles["bevel_faces"][0]].len(), 2);
    for (&id, old) in &cavity.edges {
        if let Some(new) = beveled.edges.get(&id) {
            assert_eq!(old, new);
        }
    }
}
#[test]
fn bevel_rejects_unsupported_width_protected_and_high_valence_endpoints_atomically() {
    let m = apply(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [4., 3., 2.] }),
    );
    let edge = *m.edges.keys().next().unwrap();
    let before = m.clone();
    for width in [0., -0.1, 100., f32::NAN] {
        assert!(plan(&m, &Operation::Bevel { edge, width }).is_err());
    }
    assert_eq!(m, before);
    let mut protected = m.clone();
    protected.edges.get_mut(&edge).unwrap().seam = true;
    assert!(plan(&protected, &Operation::Bevel { edge, width: 0.1 }).is_err());
    let top = select_normal(&m, [0., 0., 1.], 0.999).unwrap()[0];
    let inset = apply(
        &m,
        Operation::Inset {
            face: top,
            distance: 0.25,
        },
    );
    let vertical = *inset
        .edges
        .iter()
        .find(|(_, e)| {
            let a = inset.vertices[&e.vertices[0]];
            let b = inset.vertices[&e.vertices[1]];
            a[0] == b[0] && a[1] == b[1] && a[2] != b[2]
        })
        .unwrap()
        .0;
    assert!(
        plan(
            &inset,
            &Operation::Bevel {
                edge: vertical,
                width: 0.1
            }
        )
        .is_err()
    );
}
#[test]
fn attribute_operations_are_strict_and_preserve_geometry_and_identity() {
    let m = apply(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [4., 3., 2.] }),
    );
    let f = *m.faces.keys().next().unwrap();
    let edge = *m.edges.keys().next().unwrap();
    let painted = apply(
        &m,
        Operation::SetMaterial {
            faces: vec![f],
            material: 17,
        },
    );
    assert_eq!(painted.vertices, m.vertices);
    assert_eq!(painted.faces[&f].material, 17);
    let tagged = apply(
        &painted,
        Operation::SetEdgeAttributes {
            edges: vec![edge],
            seam: true,
            crease: 0.75,
        },
    );
    assert!(tagged.edges[&edge].seam);
    assert_eq!(tagged.edges[&edge].crease, 0.75);
    let uv = vec![[-0.0, 0.25], [1.5, 0.25], [1.5, 2.], [-0.0, 2.]];
    let mapped = apply(
        &tagged,
        Operation::SetCornerUvs {
            face: f,
            uvs: uv.clone(),
        },
    );
    assert_eq!(
        mapped.faces[&f]
            .corner_uvs
            .iter()
            .flatten()
            .map(|x| x.to_bits())
            .collect::<Vec<_>>(),
        uv.iter().flatten().map(|x| x.to_bits()).collect::<Vec<_>>()
    );
    assert_eq!(mapped.next_id, m.next_id);
    assert!(
        plan(
            &mapped,
            &Operation::SetCornerUvs {
                face: f,
                uvs: vec![]
            }
        )
        .is_err()
    );
    assert!(
        plan(
            &mapped,
            &Operation::SetEdgeAttributes {
                edges: vec![edge],
                seam: false,
                crease: 2.
            }
        )
        .is_err()
    );
    assert!(
        plan(
            &mapped,
            &Operation::SetMaterial {
                faces: vec![f, f],
                material: 0
            }
        )
        .is_err()
    );
}
#[test]
fn orthogonal_bevel_rejects_sheared_endpoint_neighborhood() {
    let mut m = apply(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [4., 3., 2.] }),
    );
    for p in m.vertices.values_mut() {
        p[0] += 0.5 * p[2];
    }
    validate(&m).unwrap();
    let edge = *m
        .edges
        .iter()
        .find(|(_, e)| {
            e.vertices
                .iter()
                .all(|v| m.vertices[v][2] == -1. && m.vertices[v][1] == -1.5)
        })
        .unwrap()
        .0;
    assert!(plan(&m, &Operation::Bevel { edge, width: 0.1 }).is_err());
}
fn network_volume_expected(m: &PolyMesh, edges: &[EdgeId], width: f32) -> f64 {
    let mut degrees = std::collections::BTreeMap::new();
    let mut length = 0.;
    for edge in edges {
        let [a, b] = m.edges[edge].vertices;
        let pa = m.vertices[&a];
        let pb = m.vertices[&b];
        length += (0..3)
            .map(|k| (f64::from(pa[k]) - f64::from(pb[k])).powi(2))
            .sum::<f64>()
            .sqrt();
        *degrees.entry(a).or_insert(0usize) += 1;
        *degrees.entry(b).or_insert(0usize) += 1;
    }
    let w = f64::from(width);
    volume(m) - 0.5 * w * w * length
        + degrees
            .values()
            .map(|&degree| (degree.saturating_sub(1)) as f64 * w * w * w / 3.)
            .sum::<f64>()
}
#[test]
fn simultaneous_two_and_three_edge_corners_share_miters_and_corner_patches() {
    let m = apply(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [4., 3., 2.] }),
    );
    let corner = *m.vertices.keys().next().unwrap();
    let incident = m
        .edges
        .iter()
        .filter(|(_, e)| e.vertices.contains(&corner))
        .map(|(&id, _)| id)
        .collect::<Vec<_>>();
    for count in [2, 3] {
        let selected = incident[..count].to_vec();
        let p = plan(
            &m,
            &Operation::BevelEdges {
                edges: selected.clone(),
                width: 0.1,
            },
        )
        .unwrap();
        let out = evaluate_reference(&p).unwrap();
        assert_eq!(p.output_roles["bevel_faces"].len(), count);
        assert_eq!(
            p.output_roles["corner_faces"].len(),
            usize::from(count == 3)
        );
        assert!((volume(&out) - network_volume_expected(&m, &selected, 0.1)).abs() < 1e-5);
        validate(&out).unwrap();
        for face in &p.output_roles["corner_faces"] {
            assert_eq!(p.provenance[face].len(), 3);
        }
        assert!(
            p.positions
                .iter()
                .filter(|r| !m.vertices.contains_key(&r.vertex))
                .all(|r| (2..=3).contains(&r.terms.len()) && r.offset == [0.; 3])
        );
        assert!(
            out.vertices
                .values()
                .all(|point| point.iter().all(|x| x.is_finite()))
        );
    }
}
#[test]
fn simultaneous_bottom_ring_preserves_face_materials_uvs_and_unaffected_edge_metadata() {
    let mut m = apply(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [4., 3., 2.] }),
    );
    for (&id, f) in &mut m.faces {
        f.material = id.0 as u32;
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| [m.vertices[v][0], m.vertices[v][1]])
            .collect();
    }
    let untouched = *m
        .edges
        .iter()
        .find(|(_, e)| e.vertices.iter().all(|v| m.vertices[v][2] == 1.))
        .unwrap()
        .0;
    m.edges.get_mut(&untouched).unwrap().seam = true;
    m.edges.get_mut(&untouched).unwrap().crease = 0.7;
    let ring = m
        .edges
        .iter()
        .filter(|(_, e)| e.vertices.iter().all(|v| m.vertices[v][2] == -1.))
        .map(|(&id, _)| id)
        .collect::<Vec<_>>();
    assert_eq!(ring.len(), 4);
    let p = plan(
        &m,
        &Operation::BevelEdges {
            edges: ring.clone(),
            width: 0.1,
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(p.output_roles["bevel_faces"].len(), 4);
    assert!(p.output_roles["corner_faces"].is_empty());
    assert_eq!(p.output_roles["modified_faces"].len(), 5);
    assert_eq!(out.edges[&untouched], m.edges[&untouched]);
    assert!((volume(&out) - network_volume_expected(&m, &ring, 0.1)).abs() < 1e-5);
    for (&id, f) in &m.faces {
        assert_eq!(out.faces[&id].material, f.material);
        for (&vertex, uv) in out.faces[&id]
            .vertices
            .iter()
            .zip(&out.faces[&id].corner_uvs)
        {
            assert!((uv[0] - out.vertices[&vertex][0]).abs() < 2e-6);
            assert!((uv[1] - out.vertices[&vertex][1]).abs() < 2e-6);
        }
    }
    for id in &p.output_roles["bevel_faces"] {
        let source = *p.provenance[id].iter().min().unwrap();
        assert_eq!(out.faces[id].material, m.faces[&source].material);
    }
}
#[test]
fn complete_box_edge_network_has_eight_explicit_corner_patches() {
    let m = apply(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [4., 3., 2.] }),
    );
    let edges = m.edges.keys().copied().collect::<Vec<_>>();
    let p = plan(
        &m,
        &Operation::BevelEdges {
            edges: edges.clone(),
            width: 0.1,
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(p.output_roles["bevel_faces"].len(), 12);
    assert_eq!(p.output_roles["corner_faces"].len(), 8);
    assert_eq!(out.vertices.len(), 24);
    assert_eq!(out.faces.len(), 26);
    assert!((volume(&out) - network_volume_expected(&m, &edges, 0.1)).abs() < 2e-5);
    validate(&out).unwrap();
}
#[test]
fn bevel_network_rejects_disconnected_duplicate_protected_and_oversized_requests() {
    let m = apply(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [4., 3., 2.] }),
    );
    let a = *m.edges.keys().next().unwrap();
    let b = *m
        .edges
        .iter()
        .find(|(_, e)| e.vertices.iter().all(|v| !m.edges[&a].vertices.contains(v)))
        .unwrap()
        .0;
    for edges in [vec![], vec![a, a], vec![a, b]] {
        assert!(plan(&m, &Operation::BevelEdges { edges, width: 0.1 }).is_err());
    }
    let all = m.edges.keys().copied().collect::<Vec<_>>();
    assert!(
        plan(
            &m,
            &Operation::BevelEdges {
                edges: all.clone(),
                width: 1.
            }
        )
        .is_err()
    );
    let mut protected = m.clone();
    protected.edges.get_mut(&a).unwrap().crease = 0.2;
    assert!(
        plan(
            &protected,
            &Operation::BevelEdges {
                edges: all,
                width: 0.1
            }
        )
        .is_err()
    );
    assert_eq!(
        m.next_id,
        apply(
            &PolyMesh::default(),
            Operation::Primitive(Primitive::Box { size: [4., 3., 2.] })
        )
        .next_id
    );
}
#[test]
fn isolated_short_edge_keeps_original_width_contract() {
    let m = apply(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box {
            size: [0.1, 3., 2.],
        }),
    );
    let edge = *m
        .edges
        .iter()
        .find(|(_, e)| {
            let a = m.vertices[&e.vertices[0]];
            let b = m.vertices[&e.vertices[1]];
            a[0] != b[0] && a[1] == b[1] && a[2] == b[2]
        })
        .unwrap()
        .0;
    let out = apply(&m, Operation::Bevel { edge, width: 0.2 });
    assert!((volume(&out) - (volume(&m) - 0.5 * 0.2 * 0.2 * 0.1)).abs() < 1e-5);
}
