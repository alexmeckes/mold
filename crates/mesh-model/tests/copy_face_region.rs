use mesh_model::*;
use std::collections::BTreeMap;
fn source() -> PolyMesh {
    serde_json::from_str(include_str!(
        "fixtures/perforated-inset-two-ports.mesh.json"
    ))
    .unwrap()
}
fn roof(m: &PolyMesh) -> Vec<FaceId> {
    m.faces
        .iter()
        .filter_map(|(&id, f)| {
            f.vertices
                .iter()
                .all(|v| m.vertices[v][2] != -2.)
                .then_some(id)
        })
        .collect()
}
fn copy(faces: Vec<FaceId>, offset: [f32; 3]) -> Operation {
    Operation::CopyFaceRegion { faces, offset }
}
fn paint(m: &mut PolyMesh) {
    for (i, (&id, f)) in m.faces.iter_mut().enumerate() {
        f.material = (i % 4) as u32;
        f.shading = if i % 2 == 0 {
            FaceShading::Smooth
        } else {
            FaceShading::Flat
        };
        for (j, uv) in f.corner_uvs.iter_mut().enumerate() {
            *uv = [if j == 0 { -0. } else { j as f32 }, i as f32 / 4.];
        }
        m.game_attributes.uv1.insert(
            id,
            (0..f.vertices.len())
                .map(|j| [if j == 0 { -0. } else { i as f32 }, j as f32 / 8.])
                .collect(),
        );
        m.game_attributes.colors.insert(
            id,
            (0..f.vertices.len())
                .map(|j| [j as f32 / 16., 0.25, if j == 0 { -0. } else { 0.5 }, 1.])
                .collect(),
        );
    }
    for (i, e) in m.edges.values_mut().enumerate() {
        e.vertices.reverse();
        e.seam = i % 2 == 0;
        e.crease = if i % 3 == 0 { 0.375 } else { -0. };
    }
}
fn assert_original(old: &PolyMesh, new: &PolyMesh) {
    for (id, p) in &old.vertices {
        assert_eq!(p.map(f32::to_bits), new.vertices[id].map(f32::to_bits));
    }
    for (id, f) in &old.faces {
        assert_eq!(
            serde_json::to_vec(f).unwrap(),
            serde_json::to_vec(&new.faces[id]).unwrap()
        );
    }
    for (id, e) in &old.edges {
        assert_eq!(
            serde_json::to_vec(e).unwrap(),
            serde_json::to_vec(&new.edges[id]).unwrap()
        );
    }
    for (id, v) in &old.game_attributes.uv1 {
        assert_eq!(
            v.iter().map(|v| v.map(f32::to_bits)).collect::<Vec<_>>(),
            new.game_attributes.uv1[id]
                .iter()
                .map(|v| v.map(f32::to_bits))
                .collect::<Vec<_>>()
        );
    }
    for (id, v) in &old.game_attributes.colors {
        assert_eq!(
            v.iter().map(|v| v.map(f32::to_bits)).collect::<Vec<_>>(),
            new.game_attributes.colors[id]
                .iter()
                .map(|v| v.map(f32::to_bits))
                .collect::<Vec<_>>()
        );
    }
}
fn mapping(old: &PolyMesh, new: &PolyMesh, p: &OperationPlan) -> BTreeMap<VertexId, VertexId> {
    let mut map = BTreeMap::new();
    for &newid in &p.output_roles["copies"] {
        let oldid = p.provenance[&newid][0];
        let a = &old.faces[&oldid];
        let b = &new.faces[&newid];
        for (&a, &b) in a.vertices.iter().zip(&b.vertices) {
            assert!(map.insert(a, b).is_none_or(|v| v == b));
        }
        let mut cloned = a.clone();
        cloned.vertices = b.vertices.clone();
        assert_eq!(
            serde_json::to_vec(&cloned).unwrap(),
            serde_json::to_vec(b).unwrap()
        );
        assert_eq!(
            old.game_attributes
                .uv1
                .get(&oldid)
                .map(|v| v.iter().map(|v| v.map(f32::to_bits)).collect::<Vec<_>>()),
            new.game_attributes
                .uv1
                .get(&newid)
                .map(|v| v.iter().map(|v| v.map(f32::to_bits)).collect::<Vec<_>>())
        );
        assert_eq!(
            old.game_attributes
                .colors
                .get(&oldid)
                .map(|v| v.iter().map(|v| v.map(f32::to_bits)).collect::<Vec<_>>()),
            new.game_attributes
                .colors
                .get(&newid)
                .map(|v| v.iter().map(|v| v.map(f32::to_bits)).collect::<Vec<_>>())
        );
    }
    map
}
#[test]
fn curved_two_port_roof_is_copied_with_literal_fields_and_all_three_rims() {
    let mut old = source();
    paint(&mut old);
    let selected = roof(&old);
    assert_eq!(selected.len(), 26);
    let p = plan(&old, &copy(selected.clone(), [0., 0., 0.5])).unwrap();
    let out = evaluate_reference(&p).unwrap();
    validate(&out).unwrap();
    assert_original(&old, &out);
    assert_eq!(
        (out.vertices.len(), out.edges.len(), out.faces.len()),
        (72, 164, 89)
    );
    assert_eq!(triangulate(&out).unwrap().mesh.triangles.len(), 126);
    assert_eq!(p.output_roles["source"], selected);
    assert_eq!(p.output_roles["untouched"].len(), 37);
    assert_eq!(p.output_roles["copies"].len(), 26);
    assert_eq!(p.output_roles["faces"], p.output_roles["copies"]);
    assert_eq!(p.vertex_roles["copies"].len(), 24);
    assert_eq!(p.vertex_roles["rim"].len(), 24);
    assert_eq!(p.edge_roles["copies"].len(), 51);
    assert_eq!(p.edge_roles["rim"].len(), 24);
    let map = mapping(&old, &out, &p);
    for (&a, &b) in &map {
        let mut expected = old.vertices[&a];
        expected[2] += 0.5;
        assert_eq!(
            expected.map(f32::to_bits),
            out.vertices[&b].map(f32::to_bits)
        );
    }
    for &id in &p.edge_roles["copies"] {
        let e = &out.edges[&id];
        let original = old
            .edges
            .values()
            .find(|a| {
                a.vertices.iter().all(|v| map.contains_key(v))
                    && a.vertices.map(|v| map[&v]) == e.vertices
            })
            .unwrap();
        assert_eq!(original.seam, e.seam);
        assert_eq!(original.crease.to_bits(), e.crease.to_bits());
    }
    let index = spatial::SpatialIndex::new(&out).unwrap();
    for x in [-1., 1.] {
        assert!(
            index
                .ray_cast([x, 0., 5.], [0., 0., -1.])
                .unwrap()
                .is_none()
        );
    }
}
#[test]
fn copied_roof_can_be_thickened_without_rebuilding_original_housing() {
    let old = source();
    let p = plan(&old, &copy(roof(&old), [0., 0., 0.5])).unwrap();
    let copied = evaluate_reference(&p).unwrap();
    let p = plan(
        &copied,
        &Operation::VariableShell {
            faces: p.output_roles["copies"].clone(),
            params: variable_shell::VariableShellParams {
                thickness: 0.125,
                placement: variable_shell::ShellPlacement::Inward,
                weights: vec![],
            },
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    validate(&out).unwrap();
    assert_original(&old, &out);
    assert_eq!(
        (out.vertices.len(), out.edges.len(), out.faces.len()),
        (96, 263, 163)
    );
    assert_eq!(triangulate(&out).unwrap().mesh.triangles.len(), 200);
    assert_eq!(
        out.vertices.len() as isize - out.edges.len() as isize + out.faces.len() as isize,
        -4
    );
    let mut incidence = BTreeMap::new();
    for f in out.faces.values() {
        for (i, j) in f.boundary_corner_pairs().unwrap() {
            let mut edge = [f.vertices[i], f.vertices[j]];
            edge.sort();
            *incidence.entry(edge).or_insert(0) += 1;
        }
    }
    assert!(incidence.values().all(|n| *n == 2));
    let index = spatial::SpatialIndex::new(&out).unwrap();
    for x in [-1., 1.] {
        assert!(
            index
                .ray_cast([x, 0., 5.], [0., 0., -1.])
                .unwrap()
                .is_none()
        );
    }
}
#[test]
fn logical_named_holes_and_zero_motion_coordinate_bits_survive() {
    let profile =
        serde_json::from_str(include_str!("fixtures/shell-two-port.profile.json")).unwrap();
    let mut old = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Profile { profile }),
        )
        .unwrap(),
    )
    .unwrap();
    for p in old.vertices.values_mut() {
        for x in p {
            if *x == 0. {
                *x = -0.;
            }
        }
    }
    paint(&mut old);
    let ids = old.faces.keys().copied().collect();
    let p = plan(&old, &copy(ids, [0., 0., 1.])).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_original(&old, &out);
    let map = mapping(&old, &out, &p);
    for (&a, &b) in &map {
        for k in 0..2 {
            assert_eq!(old.vertices[&a][k].to_bits(), out.vertices[&b][k].to_bits());
        }
    }
    let copied = &out.faces[&p.output_roles["copies"][0]];
    assert_eq!(
        copied.hole_names,
        old.faces.values().next().unwrap().hole_names
    );
    assert_eq!(copied.hole_starts.len(), 2);
    assert_eq!(p.edge_roles["rim"].len(), 12);
}
fn reject(m: &PolyMesh, op: Operation, needle: &str) {
    let before = serde_json::to_vec(m).unwrap();
    let error = plan(m, &op).unwrap_err();
    assert!(error.to_string().contains(needle), "{error}");
    assert_eq!(before, serde_json::to_vec(m).unwrap());
}
#[test]
fn malformed_closed_disconnected_contact_and_unresolved_motion_reject_atomically() {
    let m = source();
    let ids = roof(&m);
    for offset in [[0.; 3], [f32::NAN, 0., 1.], [0., 0., -0.]] {
        reject(&m, copy(ids.clone(), offset), "finite and nonzero");
    }
    reject(&m, copy(vec![], [0., 0., 1.]), "1..1024");
    reject(&m, copy(vec![ids[0], ids[0]], [0., 0., 1.]), "duplicate");
    reject(
        &m,
        copy(m.faces.keys().copied().collect(), [0., 0., 4.]),
        "open patch",
    );
    let separated = vec![ids[0], *ids.last().unwrap()];
    reject(&m, copy(separated, [0., 0., 1.]), "connected");
    // In-plane motion intersects the existing roof; inward motion crosses walls.
    assert!(plan(&m, &copy(ids.clone(), [0.125, 0., 0.])).is_err());
    assert!(plan(&m, &copy(ids.clone(), [0., 0., -1.])).is_err());
    reject(
        &m,
        copy(ids.clone(), [2.0f32.powi(-32), 0., 0.5]),
        "precision",
    );
    let mut exhausted = m;
    exhausted.next_id = u64::MAX;
    reject(&exhausted, copy(ids, [0., 0., 0.5]), "ID capacity");
}

#[test]
fn warped_quad_physical_diagonals_remain_authored_in_two_detached_poses() {
    let mut old: PolyMesh = serde_json::from_str(include_str!(
        "fixtures/perforated-inset-two-ports-quads.mesh.json"
    ))
    .unwrap();
    paint(&mut old);
    let ids = roof(&old);
    assert_eq!(ids.len(), 13);
    assert!(ids.iter().all(|id| old.faces[id].quad_diagonal.is_some()));
    for offset in [[0., 0., 0.5], [0.5, 0., 4.]] {
        let p = plan(&old, &copy(ids.clone(), offset)).unwrap();
        let out = evaluate_reference(&p).unwrap();
        assert_original(&old, &out);
        mapping(&old, &out, &p);
        assert_eq!(
            (out.vertices.len(), out.edges.len(), out.faces.len()),
            (72, 138, 63)
        );
        for &new in &p.output_roles["copies"] {
            let oldid = p.provenance[&new][0];
            assert_eq!(
                old.faces[&oldid].quad_diagonal,
                out.faces[&new].quad_diagonal
            );
        }
        assert_eq!(triangulate(&out).unwrap().mesh.triangles.len(), 126);
    }
}
#[test]
fn copying_partial_attached_faces_omits_an_unselected_chord_between_used_vertices() {
    let params = indexed_surface::Params {
        positions: vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
        faces: vec![vec![0, 2, 1], vec![0, 1, 3], vec![1, 2, 3], vec![2, 0, 3]],
        face_groups: BTreeMap::new(),
        vertex_groups: BTreeMap::new(),
        coordinate_bound: 4.,
        max_rounding_error: 0.,
        material: 9,
    };
    let initial = plan(
        &PolyMesh::default(),
        &Operation::IndexedSurface {
            params: Box::new(params),
        },
    )
    .unwrap();
    let mut old = evaluate_reference(&initial).unwrap();
    let ids = initial.output_roles["faces"][..2].to_vec();
    let mut used = std::collections::BTreeSet::new();
    for id in &ids {
        let f = &old.faces[id];
        for (a, b) in f.boundary_corner_pairs().unwrap() {
            let mut pair = [f.vertices[a], f.vertices[b]];
            pair.sort();
            used.insert(pair);
        }
    }
    let omitted = old
        .edges
        .iter()
        .find_map(|(&id, e)| {
            let mut pair = e.vertices;
            pair.sort();
            (!used.contains(&pair)).then_some(id)
        })
        .unwrap();
    old.edges.get_mut(&omitted).unwrap().seam = true;
    old.edges.get_mut(&omitted).unwrap().crease = 0.875;
    let p = plan(&old, &copy(ids, [0., 0., 3.])).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_original(&old, &out);
    assert_eq!(
        (out.vertices.len(), out.edges.len(), out.faces.len()),
        (8, 11, 6)
    );
    assert_eq!(p.edge_roles["copies"].len(), 5);
    assert_eq!(p.edge_roles["rim"].len(), 4);
    assert!(
        p.edge_roles["copies"]
            .iter()
            .all(|id| !out.edges[id].seam && out.edges[id].crease == 0.)
    );
}

#[test]
fn nonzero_exact_translation_residual_rejects_while_zero_height_control_is_clear() {
    let base = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Plane { size: [2., 2.] }),
        )
        .unwrap(),
    )
    .unwrap();
    let h = f32::from_bits((127 - 90) << 23);
    assert_ne!(h, 0.);
    assert_eq!(1f64 + f64::from(h), 1.);
    for (height, accepted) in [(0., true), (h, false)] {
        let mut source = base.clone();
        for p in source.vertices.values_mut() {
            p[2] = height;
        }
        let faces = source.faces.keys().copied().collect();
        let op = copy(faces, [0., 0., 1.]);
        if accepted {
            let plan = plan(&source, &op).unwrap();
            let out = evaluate_reference(&plan).unwrap();
            assert_original(&source, &out);
            assert!(
                plan.vertex_roles["copies"]
                    .iter()
                    .all(|v| out.vertices[v][2] == 1.)
            );
        } else {
            reject(
                &source,
                op,
                "exactly representable binary64 translation sums",
            );
        }
    }
}
