use mesh_model::{attribute_preservation::*, *};
use std::collections::BTreeSet;
fn mesh(points: &[[f32; 3]], faces: &[&[usize]]) -> PolyMesh {
    let mut m = PolyMesh::default();
    for (i, &p) in points.iter().enumerate() {
        m.vertices.insert(VertexId(i as u64 + 1), p);
    }
    let mut next = points.len() as u64 + 1;
    for face in faces {
        m.faces.insert(
            FaceId(next),
            PolyFace {
                vertices: face.iter().map(|i| VertexId(*i as u64 + 1)).collect(),
                corner_uvs: vec![[0.; 2]; face.len()],
                material: 0,
                shading: FaceShading::Smooth,
                quad_diagonal: None,
                hole_starts: vec![],
                hole_names: vec![],
            },
        );
        next += 1;
    }
    let mut pairs = BTreeSet::new();
    for f in m.faces.values() {
        for (i, j) in f.boundary_corner_pairs().unwrap() {
            let mut ends = [f.vertices[i], f.vertices[j]];
            ends.sort();
            pairs.insert(ends);
        }
    }
    for ends in pairs {
        m.edges.insert(
            EdgeId(next),
            PolyEdge {
                vertices: ends,
                seam: false,
                crease: 0.,
            },
        );
        next += 1;
    }
    m.next_id = next;
    m
}
fn tetra() -> PolyMesh {
    mesh(
        &[[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
        &[&[0, 2, 1], &[0, 1, 3], &[0, 3, 2], &[1, 2, 3]],
    )
}
fn plane(split: bool) -> PolyMesh {
    let faces: Vec<&[usize]> = if split {
        vec![&[0, 1, 2], &[0, 2, 3]]
    } else {
        vec![&[0, 1, 2, 3]]
    };
    mesh(
        &[[0., 0., 0.], [1., 0., 0.], [1., 1., 0.], [0., 1., 0.]],
        &faces,
    )
}
fn audit(a: &PolyMesh, b: &PolyMesh) -> Report {
    inspect(a, b, &Options::default()).unwrap()
}
fn channels(m: &mut PolyMesh) {
    for (&id, f) in &m.faces {
        m.game_attributes
            .uv1
            .insert(id, vec![[0.25, 0.5]; f.vertices.len()]);
        m.game_attributes
            .colors
            .insert(id, vec![[0.1, 0.2, 0.3, 1.]; f.vertices.len()]);
    }
}
#[test]
fn identity_optional_channels_and_immutability() {
    let mut m = tetra();
    for mode in 0..3 {
        if mode == 1 {
            channels(&mut m);
        }
        if mode == 2 {
            let id = *m.faces.keys().next().unwrap();
            m.game_attributes.uv1.remove(&id);
        }
        let before = m.clone();
        let r = audit(&m, &m);
        assert!(r.passed);
        assert_eq!(r.total_failures, 0);
        assert_eq!(m, before);
    }
    let m = tetra();
    let r = audit(&m, &m);
    assert_eq!(r.protected_vertices, 0);
    assert_eq!(r.protected_edges, 0);
}
#[test]
fn crease_and_seam_are_protected_and_edge_ids_may_change() {
    for seam in [false, true] {
        let mut source = tetra();
        let id = *source.edges.keys().next().unwrap();
        if seam {
            source.edges.get_mut(&id).unwrap().seam = true;
        } else {
            source.edges.get_mut(&id).unwrap().crease = 0.75;
        }
        let mut candidate = source.clone();
        let e = candidate.edges.remove(&id).unwrap();
        let new = EdgeId(candidate.next_id);
        candidate.next_id += 1;
        candidate.edges.insert(new, e);
        assert!(audit(&source, &candidate).passed);
        let e = candidate.edges.get_mut(&new).unwrap();
        e.seam = false;
        e.crease = 0.;
        let r = audit(&source, &candidate);
        assert!(!r.passed);
        assert_eq!(r.protected_vertices, 2);
        assert_eq!(r.protected_edges, 1);
        assert_eq!(r.edge_hotspots[0].source_edge, id);
        assert_eq!(r.edge_hotspots[0].candidate_edge, Some(new));
        assert!(r.edge_hotspots[0].reasons.contains(&if seam {
            FailureReason::SeamChanged
        } else {
            FailureReason::CreaseChanged
        }));
    }
}
#[test]
fn each_corner_channel_and_label_damage_is_observed() {
    let mut source = plane(true);
    channels(&mut source);
    let id = *source.faces.keys().next().unwrap();
    for damage in 0..5 {
        let mut c = source.clone();
        match damage {
            0 => c.faces.get_mut(&id).unwrap().corner_uvs[0][0] = -0.,
            1 => c.game_attributes.uv1.get_mut(&id).unwrap()[0][1] = 0.75,
            2 => c.game_attributes.colors.get_mut(&id).unwrap()[0][2] = 0.4,
            3 => c.faces.get_mut(&id).unwrap().material = 8,
            _ => c.faces.get_mut(&id).unwrap().shading = FaceShading::Flat,
        }
        let r = audit(&source, &c);
        assert!(!r.passed, "damage {damage}");
        assert!(r.failed_vertices > 0);
        assert!(r.failed_edges > 0);
        assert!(r.vertex_hotspots.iter().any(|w| w.extra_class.is_some()));
    }
}
#[test]
fn source_discontinuities_protect_closed_mesh_without_explicit_metadata() {
    for damage in 0..5 {
        let mut source = tetra();
        channels(&mut source);
        let id = *source.faces.keys().next().unwrap();
        match damage {
            0 => source.faces.get_mut(&id).unwrap().corner_uvs[0][0] = 1.,
            1 => source.game_attributes.uv1.get_mut(&id).unwrap()[0][0] = 1.,
            2 => source.game_attributes.colors.get_mut(&id).unwrap()[0][0] = 1.,
            3 => source.faces.get_mut(&id).unwrap().material = 4,
            _ => source.faces.get_mut(&id).unwrap().shading = FaceShading::Flat,
        }
        let r = audit(&source, &source);
        assert!(r.passed);
        assert!(r.protected_edges >= 2);
        assert!(r.protected_vertices >= 3);
    }
}
#[test]
fn missing_protected_vertex_and_segment_are_reported_for_valid_candidates() {
    let source = plane(false);
    let mut c = source.clone();
    let old = VertexId(1);
    let new = VertexId(c.next_id);
    c.next_id += 1;
    let p = c.vertices.remove(&old).unwrap();
    c.vertices.insert(new, p);
    for f in c.faces.values_mut() {
        for v in &mut f.vertices {
            if *v == old {
                *v = new;
            }
        }
    }
    for e in c.edges.values_mut() {
        for v in &mut e.vertices {
            if *v == old {
                *v = new;
            }
        }
    }
    let r = audit(&source, &c);
    assert!(!r.passed);
    assert!(
        r.vertex_hotspots
            .iter()
            .any(|w| w.reasons.contains(&FailureReason::MissingVertex))
    );
    let mut source = plane(true);
    let diagonal = source
        .edges
        .values_mut()
        .find(|e| e.vertices == [VertexId(1), VertexId(3)])
        .unwrap();
    diagonal.seam = true;
    let r = audit(&source, &plane(false));
    assert!(!r.passed);
    assert_eq!(r.failed_edges, 1);
    assert!(
        r.edge_hotspots[0]
            .reasons
            .contains(&FailureReason::MissingEdge)
    );
}
#[test]
fn channel_availability_global_labels_position_bits_and_witness_bounds() {
    let mut source = plane(false);
    channels(&mut source);
    let mut c = source.clone();
    c.game_attributes.uv1.clear();
    let r = inspect(&source, &c, &Options { hotspot_limit: 1 }).unwrap();
    assert!(!r.channel_availability_exact);
    assert_eq!(r.failed_vertices, 4);
    assert_eq!(r.failed_edges, 4);
    assert_eq!(r.vertex_hotspots.len(), 1);
    assert_eq!(r.edge_hotspots.len(), 1);
    assert_eq!(r.total_failures, 9);
    let mut c = source.clone();
    c.vertices.get_mut(&VertexId(1)).unwrap()[0] = -0.;
    let r = audit(&source, &c);
    assert!(
        r.vertex_hotspots[0]
            .reasons
            .contains(&FailureReason::PositionChanged)
    );
    let mut c = source.clone();
    for f in c.faces.values_mut() {
        f.material = 7;
    }
    assert!(!audit(&source, &c).material_shading_labels_exact);
    let absent = plane(false);
    assert!(audit(&absent, &absent).channel_availability_exact);
}
#[test]
fn invalid_options_inputs_and_derived_budget_reject() {
    let m = plane(false);
    for n in [0, 65, usize::MAX] {
        assert!(inspect(&m, &m, &Options { hotspot_limit: n }).is_err());
    }
    let mut c = m.clone();
    c.vertices.get_mut(&VertexId(1)).unwrap()[0] = f32::NAN;
    assert!(inspect(&m, &c, &Options::default()).is_err());
    let mut c = m.clone();
    c.faces.values_mut().next().unwrap().corner_uvs.clear();
    assert!(inspect(&m, &c, &Options::default()).is_err());
    let mut c = m.clone();
    c.faces.values_mut().next().unwrap().vertices = vec![VertexId(1); quality::MAX_TRIANGLES + 3];
    assert!(inspect(&m, &c, &Options::default()).is_err());
    let mut c = m.clone();
    c.game_attributes
        .colors
        .insert(*c.faces.keys().next().unwrap(), vec![[1.; 4]]);
    assert!(inspect(&m, &c, &Options::default()).is_err());
    let mut c = m.clone();
    for i in 100..quality::MAX_VERTICES + 101 {
        c.vertices.insert(VertexId(i as u64), [0.; 3]);
    }
    assert!(inspect(&m, &c, &Options::default()).is_err());
}

#[test]
fn holes_use_ring_boundaries_without_outer_to_hole_phantom_edges() {
    let mut m = mesh(
        &[
            [0., 0., 0.],
            [4., 0., 0.],
            [4., 4., 0.],
            [0., 4., 0.],
            [1., 1., 0.],
            [1., 3., 0.],
            [3., 3., 0.],
            [3., 1., 0.],
        ],
        &[&[0, 1, 2, 3], &[4, 5, 6, 7]],
    );
    let ids = m.faces.keys().copied().collect::<Vec<_>>();
    let inner = m.faces.remove(&ids[1]).unwrap();
    let f = m.faces.get_mut(&ids[0]).unwrap();
    f.hole_starts = vec![4];
    f.hole_names = vec!["opening".into()];
    f.vertices.extend(inner.vertices);
    f.corner_uvs.extend(inner.corner_uvs);
    let r = audit(&m, &m);
    assert!(r.passed);
    assert_eq!(r.protected_edges, 8);
    assert_eq!(r.protected_vertices, 8);
    let mut c = m.clone();
    c.faces.get_mut(&ids[0]).unwrap().corner_uvs[4][0] = 1.;
    let r = audit(&m, &c);
    assert!(!r.passed);
    assert_eq!(r.failed_edges, 2);
    assert_eq!(r.failed_vertices, 1);
}

#[test]
fn empty_source_rejects_but_empty_candidate_reports_missing_features() {
    let m = plane(false);
    assert!(inspect(&PolyMesh::default(), &m, &Options::default()).is_err());
    let r = audit(&m, &PolyMesh::default());
    assert!(!r.passed);
    assert_eq!(r.failed_vertices, 4);
    assert_eq!(r.failed_edges, 4);
}

#[test]
fn options_and_report_are_typed_and_orphan_edges_reject() {
    assert_eq!(
        serde_json::from_str::<Options>("{}").unwrap(),
        Options::default()
    );
    assert!(serde_json::from_str::<Options>(r#"{"unexpected":1}"#).is_err());
    let m = plane(false);
    let r = audit(&m, &m);
    let encoded = serde_json::to_string(&r).unwrap();
    assert_eq!(serde_json::from_str::<Report>(&encoded).unwrap(), r);
    let mut c = m.clone();
    c.edges.insert(
        EdgeId(c.next_id),
        PolyEdge {
            vertices: [VertexId(1), VertexId(3)],
            seam: true,
            crease: 0.,
        },
    );
    c.next_id += 1;
    assert!(inspect(&m, &c, &Options::default()).is_err());
}
