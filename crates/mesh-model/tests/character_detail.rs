use mesh_model::{character_detail::*, character_topology::*, *};
fn plane() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Plane { size: [4.; 2] }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn near(a: [f32; 3], b: [f32; 3]) {
    for (x, y) in a.into_iter().zip(b) {
        assert!((x - y).abs() < 3e-6, "{a:?} != {b:?}");
    }
}
fn rotate(p: [f32; 3]) -> [f32; 3] {
    [p[0] + 1., -p[2] + 2., p[1] - 3.]
}
#[test]
fn frame_transport_rotates_multilevel_detail_and_leaves_v1_rebuild_unchanged() {
    let m = plane();
    let mut h = MultiresHierarchy::new(m.clone(), 2).unwrap();
    let level1 = evaluate_subdivision(&m, 1).unwrap().mesh;
    let v = *level1.vertices.keys().next().unwrap();
    h.set_detail(1, v, [0.02, 0.03, 0.04]).unwrap();
    let v2 = *h.evaluate().unwrap().mesh.vertices.keys().last().unwrap();
    h.set_detail(2, v2, [0.03, 0.04, 0.05]).unwrap();
    let original = h.clone();
    let before = h.evaluate().unwrap().mesh;
    let mut cage = m.clone();
    for p in cage.vertices.values_mut() {
        *p = rotate(*p);
    }
    let transported = transport_detail(&h, cage.clone()).unwrap();
    let after = transported.evaluate().unwrap().mesh;
    for (&v, p) in &before.vertices {
        near(after.vertices[&v], rotate(*p));
    }
    let rebuilt = h.rebuild(cage).unwrap();
    assert_eq!(rebuilt.detail, h.detail);
    assert_eq!(h, original);
    let roundtrip: MultiresHierarchy =
        serde_json::from_slice(&serde_json::to_vec(&transported).unwrap()).unwrap();
    assert_eq!(roundtrip, transported);
    roundtrip.evaluate().unwrap();
}
#[test]
fn transport_rejects_topology_and_degenerate_edits_atomically() {
    let m = plane();
    let mut h = MultiresHierarchy::new(m.clone(), 1).unwrap();
    let v = *h.evaluate().unwrap().mesh.vertices.keys().next().unwrap();
    h.set_detail(1, v, [0., 0., 0.1]).unwrap();
    let original = h.clone();
    let mut changed = m.clone();
    changed.faces.values_mut().next().unwrap().material = 9;
    assert!(transport_detail(&h, changed).is_err());
    let mut degenerate = m;
    for p in degenerate.vertices.values_mut() {
        p[1] = 0.;
    }
    assert!(transport_detail(&h, degenerate).is_err());
    assert_eq!(h, original);
}
#[test]
fn reprojection_honors_selected_layer_reports_mismatch_and_changes_topology_explicitly() {
    let source = obj::import_obj("v -4 -4 0\nv 4 -4 0\nv 4 4 0\nv -4 4 0\nv -4 -4 0.2\nv 4 -4 0.2\nv 4 4 0.2\nv -4 4 0.2\nf 1 2 3 4\nf 5 6 7 8\n", &obj::ImportOptions::default(), 1).unwrap().mesh;
    let h = MultiresHierarchy::new(source, 0).unwrap();
    let selected = *h.cage.faces.keys().last().unwrap();
    let target = plane();
    let out = reproject_detail(&h, target.clone(), 1, 1, &[selected], 0.3).unwrap();
    assert!((out.max_distance - 0.2).abs() < 1e-7);
    assert!((out.rms_distance - 0.2).abs() < 1e-7);
    assert!(
        out.projection
            .samples
            .iter()
            .all(|h| h.as_ref().unwrap().face == selected)
    );
    let mesh = out.hierarchy.evaluate().unwrap().mesh;
    assert!(mesh.vertices.values().all(|p| (p[2] - 0.2).abs() < 1e-7));
    assert!(reproject_detail(&h, target, 1, 1, &[selected], 0.1).is_err());
}

#[test]
fn reprojection_rejects_unselected_missing_duplicate_or_nonfinite_reference() {
    let m = plane();
    let h = MultiresHierarchy::new(m.clone(), 0).unwrap();
    let face = *m.faces.keys().next().unwrap();
    for faces in [vec![], vec![FaceId(u64::MAX)], vec![face, face]] {
        assert!(reproject_detail(&h, m.clone(), 1, 1, &faces, 0.1).is_err());
    }
    assert!(reproject_detail(&h, m.clone(), 1, 1, &[face], f32::NAN).is_err());
    assert!(reproject_detail(&h, m, 1, 0, &[face], 0.1).is_err());
}

#[test]
fn transport_rejects_authored_detail_lost_after_translation_without_mutating_source() {
    let cage = plane();
    let mut h = MultiresHierarchy::new(cage.clone(), 1).unwrap();
    let center = *h
        .evaluate()
        .unwrap()
        .mesh
        .vertices
        .iter()
        .find(|(_, p)| **p == [0.; 3])
        .unwrap()
        .0;
    h.set_detail(1, center, [0., 0., 1e-8]).unwrap();
    let original = h.clone();
    let mut moved = cage.clone();
    for p in moved.vertices.values_mut() {
        p[2] += 2.;
    }
    assert!(h.rebuild(moved.clone()).is_err());
    let error = transport_detail(&h, moved).unwrap_err().to_string();
    assert!(error.contains("unresolved in f32"), "{error}");
    assert_eq!(h, original);
    // Loss of one meaningful component must reject even when other components
    // survive; preservation is stronger than merely retaining a nonzero vector.
    h.set_detail(1, center, [0.01, 0., 1e-8]).unwrap();
    let mut moved = cage;
    for p in moved.vertices.values_mut() {
        p[2] += 2.;
    }
    assert!(transport_detail(&h, moved).is_err());
}

#[test]
fn transport_quarter_turn_does_not_promote_frame_roundoff_into_authored_detail() {
    let mut cage = plane();
    // An oblique frame forces nontrivial dot products when the exactly zero
    // world component is reconstructed after the quarter turn.
    for p in cage.vertices.values_mut() {
        *p = [0.8 * p[0], p[1], -0.6 * p[0]];
    }
    let mut h = MultiresHierarchy::new(cage.clone(), 1).unwrap();
    let vertex = *h.evaluate().unwrap().mesh.vertices.keys().next().unwrap();
    h.set_detail(1, vertex, [0., 0.012, 0.006]).unwrap();
    let mut moved = cage;
    for p in moved.vertices.values_mut() {
        *p = [-p[1], p[0], p[2]];
    }
    let out = transport_detail(&h, moved).unwrap();
    near(out.detail[0].displacement, [-0.012, 0., 0.006]);
}
