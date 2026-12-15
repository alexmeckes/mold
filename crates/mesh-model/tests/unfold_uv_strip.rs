use mesh_model::{
    game::{self, Edit, GameOperation},
    *,
};
use std::collections::BTreeSet;

fn strip(closed: bool) -> (PolyMesh, Vec<FaceId>) {
    let stations: Vec<[f32; 2]> = if closed {
        vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]]
    } else {
        vec![[0., 0.], [1., 0.], [1., 1.], [2., 1.], [3., 1.]]
    };
    let mut m = PolyMesh::default();
    for (i, p) in stations.iter().enumerate() {
        for j in 0..2 {
            m.vertices
                .insert(VertexId((2 * i + j + 1) as u64), [p[0], j as f32, p[1]]);
        }
    }
    m.next_id = m.vertices.len() as u64 + 1;
    let count = if closed {
        stations.len()
    } else {
        stations.len() - 1
    };
    for i in 0..count {
        let j = (i + 1) % stations.len();
        let vertices = [2 * i + 1, 2 * j + 1, 2 * j + 2, 2 * i + 2]
            .map(|v| VertexId(v as u64))
            .to_vec();
        let corner_uvs: Vec<_> = vertices
            .iter()
            .map(|v| {
                let p = m.vertices[v];
                [0.25 + p[0] * 0.02 + p[2] * 0.03, 0.375 + p[1] * 0.1]
            })
            .collect();
        let id = FaceId(m.next_id);
        m.next_id += 1;
        m.game_attributes.uv1.insert(id, corner_uvs.clone());
        m.game_attributes
            .colors
            .insert(id, vec![[0.2, 0.4, 0.6, 1.]; 4]);
        m.faces.insert(
            id,
            PolyFace {
                vertices,
                corner_uvs,
                material: 7,
                shading: FaceShading::Smooth,
                quad_diagonal: None,
                hole_starts: vec![],
                hole_names: vec![],
            },
        );
    }
    let pairs: BTreeSet<_> = m
        .faces
        .values()
        .flat_map(|f| {
            (0..4).map(move |i| {
                let mut p = [f.vertices[i], f.vertices[(i + 1) % 4]];
                p.sort();
                p
            })
        })
        .collect();
    for vertices in pairs {
        m.edges.insert(
            EdgeId(m.next_id),
            PolyEdge {
                vertices,
                seam: false,
                crease: 0.375,
            },
        );
        m.next_id += 1;
    }
    validate(&m).unwrap();
    let faces = m.faces.keys().copied().collect();
    (m, faces)
}

fn request(faces: &[FaceId], channel: u32, closed: bool) -> Operation {
    Operation::Game(GameOperation::Edit {
        faces: faces.to_vec(),
        edit: Edit::UnfoldUvStrip {
            channel,
            texture_size: [1024, 512],
            pixels_per_unit: 64.,
            start_edge: [[0., 0., 0.], [1., 0., 0.]],
            anchor: [0.; 3],
            rows: 1,
            seam_path: vec![],
            seam_edge: closed.then_some([[0., 0., 0.], [0., 1., 0.]]),
        },
    })
}
fn eval(m: &PolyMesh, op: &Operation) -> PolyMesh {
    evaluate_reference(&plan(m, op).unwrap()).unwrap()
}
fn uv(m: &PolyMesh, id: FaceId, channel: u32) -> &[[f32; 2]] {
    if channel == 0 {
        &m.faces[&id].corner_uvs
    } else {
        &m.game_attributes.uv1[&id]
    }
}
fn assert_metric(m: &PolyMesh, faces: &[FaceId], channel: u32) {
    let report = game::uv_diagnostics::inspect(m, faces, channel, [1024, 512]).unwrap();
    assert!(report.overlaps.is_empty());
    for t in report.triangles {
        assert!((t.texels_per_unit - 64.).abs() < 1e-4);
    }
    for &id in faces {
        let f = &m.faces[&id];
        for i in 0..4 {
            for j in i + 1..4 {
                let a = m.vertices[&f.vertices[i]].map(f64::from);
                let b = m.vertices[&f.vertices[j]].map(f64::from);
                let world = (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt();
                let a = uv(m, id, channel)[i].map(f64::from);
                let b = uv(m, id, channel)[j].map(f64::from);
                let pixels =
                    ((1024. * (a[0] - b[0])).powi(2) + (512. * (a[1] - b[1])).powi(2)).sqrt();
                assert!(
                    (pixels - 64. * world).abs() < 1e-4,
                    "{id:?} corners {i}/{j}"
                );
            }
        }
    }
}

#[test]
fn folded_open_strip_preserves_hinge_lengths_anchor_neighbors_and_other_attributes() {
    for channel in [0, 1] {
        let (before, all) = strip(false);
        let faces = &all[..3]; // final coplanar face is an unselected neighbor
        let after = eval(&before, &request(faces, channel, false));
        validate(&after).unwrap();
        assert_metric(&after, faces, channel);
        assert_eq!(
            uv(&after, faces[0], channel)[0],
            uv(&before, faces[0], channel)[0]
        );
        for (i, &id) in faces.iter().enumerate() {
            let expected = [
                [i as f32, 0.],
                [(i + 1) as f32, 0.],
                [(i + 1) as f32, 1.],
                [i as f32, 1.],
            ];
            for (actual, p) in uv(&after, id, channel).iter().zip(expected) {
                assert!((actual[0] - (0.25 + p[0] / 16.)).abs() < 1e-6);
                assert!((actual[1] - (0.375 + p[1] / 8.)).abs() < 1e-6);
            }
        }
        let mut restored = after.clone();
        for &id in faces {
            if channel == 0 {
                restored.faces.get_mut(&id).unwrap().corner_uvs =
                    before.faces[&id].corner_uvs.clone();
            } else {
                restored
                    .game_attributes
                    .uv1
                    .insert(id, before.game_attributes.uv1[&id].clone());
            }
        }
        assert_eq!(restored, before);
    }
}

#[test]
fn closed_square_cuff_creates_two_uv_copies_only_on_authored_hinge_cut() {
    let (before, faces) = strip(true);
    let after = eval(&before, &request(&faces, 0, true));
    assert_metric(&after, &faces, 0);
    for i in 0..3 {
        assert_eq!(uv(&after, faces[i], 0)[1], uv(&after, faces[i + 1], 0)[0]);
        assert_eq!(uv(&after, faces[i], 0)[2], uv(&after, faces[i + 1], 0)[3]);
    }
    assert_eq!(
        after.faces[&faces[0]].vertices[0],
        after.faces[&faces[3]].vertices[1]
    );
    let left = uv(&after, faces[0], 0)[0];
    let right = uv(&after, faces[3], 0)[1];
    assert_eq!(left, [0.25, 0.375]);
    assert_eq!(right, [0.5, 0.375]);
    assert_eq!(before.vertices, after.vertices);
    let mut expected_edges = before.edges.clone();
    let cut = [
        before.faces[&faces[0]].vertices[0],
        before.faces[&faces[0]].vertices[3],
    ];
    let seam = expected_edges
        .values_mut()
        .find(|e| e.vertices == cut || e.vertices == [cut[1], cut[0]])
        .unwrap();
    seam.seam = true;
    assert_eq!(expected_edges, after.edges);
}

#[test]
fn reversed_start_direction_and_seed_corner_anchor_are_respected() {
    let (m, all) = strip(false);
    let faces = &all[..3];
    let mut op = request(faces, 0, false);
    if let Operation::Game(GameOperation::Edit {
        edit: Edit::UnfoldUvStrip {
            start_edge, anchor, ..
        },
        ..
    }) = &mut op
    {
        start_edge.reverse();
        *anchor = [1., 1., 0.];
    }
    let out = eval(&m, &op);
    assert_metric(&out, faces, 0);
    let old = uv(&m, faces[0], 0);
    let new = uv(&out, faces[0], 0);
    assert_eq!(new[2], old[2]);
    assert!((new[0][0] - new[1][0] - 0.0625).abs() < 1e-6);
    assert_eq!(new[0][1], new[1][1]);
}

#[test]
fn missing_or_invalid_cut_and_invalid_seed_requests_reject_atomically() {
    for closed in [false, true] {
        let (m, faces) = strip(closed);
        let base = request(&faces, 0, closed);
        for case in 0..6 {
            let mut op = base.clone();
            if let Operation::Game(GameOperation::Edit {
                edit:
                    Edit::UnfoldUvStrip {
                        seam_edge,
                        start_edge,
                        anchor,
                        texture_size,
                        pixels_per_unit,
                        ..
                    },
                ..
            }) = &mut op
            {
                match case {
                    0 => {
                        *seam_edge = if closed {
                            None
                        } else {
                            Some([[0., 0., 0.], [0., 1., 0.]])
                        }
                    }
                    1 => *seam_edge = Some([[0., 0., 0.], [1., 0., 0.]]), // boundary, never a hinge
                    2 => *start_edge = [[1., 0., 0.], [1., 1., 0.]],      // shared hinge
                    3 => *anchor = [2., 1., 1.],                          // not a seed corner
                    4 => *texture_size = [0, 512],
                    _ => *pixels_per_unit = f64::NAN,
                }
            }
            assert!(plan(&m, &op).is_err(), "closed={closed}, case={case}");
            assert_eq!(m, strip(closed).0);
        }
    }
}

#[test]
fn authored_start_coordinates_must_match_widened_source_exactly() {
    let (mut m, all) = strip(false);
    for p in m.vertices.values_mut() {
        p[0] *= 0.8;
        p[2] *= 0.6;
    }
    let faces = &all[..3];
    let mut op = request(faces, 0, false);
    if let Operation::Game(GameOperation::Edit {
        edit: Edit::UnfoldUvStrip { start_edge, .. },
        ..
    }) = &mut op
    {
        start_edge[1] = [f64::from(0.8_f32), 0., 0.];
    }
    eval(&m, &op);
    if let Operation::Game(GameOperation::Edit {
        edit: Edit::UnfoldUvStrip { start_edge, .. },
        ..
    }) = &mut op
    {
        start_edge[1][0] = 0.8_f64;
    }
    assert!(plan(&m, &op).is_err());
}

#[test]
fn branched_and_disconnected_face_domains_reject() {
    let m = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Game(GameOperation::Create {
                surface: game::Surface::Grid {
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
    let center = |f: &PolyFace| {
        let mut p = [0.; 2];
        for v in &f.vertices {
            for (k, x) in p.iter_mut().enumerate() {
                *x += m.vertices[v][k] / 4.;
            }
        }
        p
    };
    let faces: Vec<_> = m
        .faces
        .iter()
        .filter(|(_, f)| {
            let p = center(f);
            p == [0.5, 0.5] || p == [-0.5, 0.5] || p == [1.5, 0.5] || p == [0.5, 1.5]
        })
        .map(|(&id, _)| id)
        .collect();
    assert_eq!(faces.len(), 4);
    let seed = *faces
        .iter()
        .find(|&&id| center(&m.faces[&id]) == [-0.5, 0.5])
        .unwrap();
    let f = &m.faces[&seed];
    // The leftmost edge is a genuine selected-domain boundary edge.
    let i = (0..4)
        .find(|&i| {
            m.vertices[&f.vertices[i]][0] == -1. && m.vertices[&f.vertices[(i + 1) % 4]][0] == -1.
        })
        .unwrap();
    let a = m.vertices[&f.vertices[i]].map(f64::from);
    let b = m.vertices[&f.vertices[(i + 1) % 4]].map(f64::from);
    let op = Operation::Game(GameOperation::Edit {
        faces,
        edit: Edit::UnfoldUvStrip {
            channel: 0,
            texture_size: [1024, 512],
            pixels_per_unit: 64.,
            start_edge: [a, b],
            anchor: a,
            rows: 1,
            seam_path: vec![],
            seam_edge: None,
        },
    });
    assert!(plan(&m, &op).is_err());
    let (m, all) = strip(false);
    assert!(plan(&m, &request(&[all[0], all[3]], 0, false)).is_err());
}

#[test]
fn developed_strip_overlap_is_rejected_even_with_distinct_station_vertices() {
    let (mut m, faces) = strip(false);
    // Four convex annular sectors each span 100 degrees. All five station
    // coordinates are distinct, but the last panel overlaps the first in its
    // planar development. Topological chain validation alone cannot detect it.
    for (i, degrees) in [0_f64, 100., 200., 300., 400.].into_iter().enumerate() {
        let angle = degrees.to_radians();
        for j in 0..2 {
            let radius = 1. + j as f64;
            // Fold the final sector 90 degrees about station 3's radial
            // hinge. The physical mesh is embedded; its unfolded image overlaps.
            let unit = if i == 4 {
                let hinge = 300_f64.to_radians();
                let sweep = 100_f64.to_radians();
                [
                    hinge.cos() * sweep.cos(),
                    hinge.sin() * sweep.cos(),
                    sweep.sin(),
                ]
            } else {
                [angle.cos(), angle.sin(), 0.]
            };
            m.vertices.insert(
                VertexId((2 * i + j + 1) as u64),
                unit.map(|x| (radius * x) as f32),
            );
        }
    }
    validate(&m).unwrap();
    let mut op = request(&faces, 0, false);
    if let Operation::Game(GameOperation::Edit {
        edit: Edit::UnfoldUvStrip {
            start_edge, anchor, ..
        },
        ..
    }) = &mut op
    {
        *start_edge = [
            m.vertices[&VertexId(1)].map(f64::from),
            m.vertices[&VertexId(3)].map(f64::from),
        ];
        *anchor = start_edge[0];
    }
    let error = plan(&m, &op).unwrap_err().to_string();
    assert!(error.contains("overlap"), "{error}");
}

#[test]
fn existing_internal_seam_flags_are_metadata_and_are_preserved() {
    let (mut m, faces) = strip(false);
    let hinge = [VertexId(3), VertexId(4)];
    let edge = m.edges.values_mut().find(|e| e.vertices == hinge).unwrap();
    edge.seam = true;
    let out = eval(&m, &request(&faces, 0, false));
    assert_eq!(out.edges, m.edges);
    assert_eq!(uv(&out, faces[0], 0)[1], uv(&out, faces[1], 0)[0]);
    assert_eq!(uv(&out, faces[0], 0)[2], uv(&out, faces[1], 0)[3]);
}

#[test]
fn concave_seed_face_is_rejected() {
    let (mut m, faces) = strip(false);
    // Make the first planar quad concave; request only this face so no
    // selected neighboring panel can be responsible for the rejection.
    m.vertices.insert(VertexId(4), [0.25, 0.25, 0.]);
    m.faces.retain(|id, _| *id == faces[0]);
    m.game_attributes.uv1.retain(|id, _| *id == faces[0]);
    m.game_attributes.colors.retain(|id, _| *id == faces[0]);
    m.vertices.retain(|id, _| id.0 <= 4);
    m.edges.retain(|_, e| e.vertices.iter().all(|id| id.0 <= 4));
    validate(&m).unwrap();
    assert!(plan(&m, &request(&faces[..1], 0, false)).is_err());
}

#[test]
fn warped_quad_with_an_explicit_diagonal_cannot_be_unfolded_as_a_plane() {
    let (mut m, faces) = strip(false);
    let vertex = m.faces[&faces[0]].vertices[3];
    m.vertices.get_mut(&vertex).unwrap()[2] += 0.125;
    m.faces.get_mut(&faces[0]).unwrap().quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    validate(&m).unwrap();
    let error = plan(&m, &request(&faces[..1], 0, false))
        .unwrap_err()
        .to_string();
    assert!(error.contains("nonplanar"), "{error}");
}

#[test]
fn closed_band_cut_can_be_opposite_the_seed_face() {
    let (m, faces) = strip(true);
    let mut op = request(&faces, 0, true);
    if let Operation::Game(GameOperation::Edit {
        edit: Edit::UnfoldUvStrip { seam_edge, .. },
        ..
    }) = &mut op
    {
        *seam_edge = Some([[1., 0., 1.], [1., 1., 1.]]);
    }
    let after = eval(&m, &op);
    assert_metric(&after, &faces, 0);
    assert_eq!(uv(&after, faces[0], 0)[0], uv(&m, faces[0], 0)[0]);
    for i in 0..4 {
        let outgoing = uv(&after, faces[i], 0)[1];
        let incoming = uv(&after, faces[(i + 1) % 4], 0)[0];
        if i == 1 {
            assert_ne!(outgoing[0], incoming[0]);
            assert_eq!(outgoing[1], incoming[1]);
        } else {
            assert_eq!(outgoing, incoming);
        }
    }
}
