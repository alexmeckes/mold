use mesh_model::{
    game::{self, Edit, GameOperation},
    *,
};
use std::collections::{BTreeMap, BTreeSet};

// Row-major quad grid around a piecewise linear cross-section. Every panel is
// planar even when consecutive rows have different taper slopes.
fn band(closed: bool, radii: &[f32]) -> (PolyMesh, Vec<FaceId>) {
    let stations = if closed {
        vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]]
    } else {
        vec![[0., 0.], [1., 0.], [1., 1.], [2., 1.]]
    };
    let columns = stations.len() - usize::from(!closed);
    let mut mesh = PolyMesh::default();
    let vertex = |row: usize, col: usize| VertexId((row * stations.len() + col + 1) as u64);
    for (row, &radius) in radii.iter().enumerate() {
        for (col, p) in stations.iter().enumerate() {
            mesh.vertices.insert(
                vertex(row, col),
                [
                    (p[0] - 0.5) * radius,
                    row as f32 * 0.8,
                    (p[1] - 0.5) * radius,
                ],
            );
        }
    }
    mesh.next_id = mesh.vertices.len() as u64 + 1;
    for row in 0..radii.len() - 1 {
        for col in 0..columns {
            let next = (col + 1) % stations.len();
            let vertices = vec![
                vertex(row, col),
                vertex(row, next),
                vertex(row + 1, next),
                vertex(row + 1, col),
            ];
            let id = FaceId(mesh.next_id);
            mesh.next_id += 1;
            let corner_uvs = vec![[0.25, 0.375]; 4];
            mesh.game_attributes.uv1.insert(id, corner_uvs.clone());
            mesh.game_attributes
                .colors
                .insert(id, vec![[0.2, 0.4, 0.6, 1.]; 4]);
            mesh.faces.insert(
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
    }
    let pairs: BTreeSet<_> = mesh
        .faces
        .values()
        .flat_map(|f| {
            (0..4).map(move |i| {
                let mut edge = [f.vertices[i], f.vertices[(i + 1) % 4]];
                edge.sort();
                edge
            })
        })
        .collect();
    for vertices in pairs {
        mesh.edges.insert(
            EdgeId(mesh.next_id),
            PolyEdge {
                vertices,
                seam: false,
                crease: 0.375,
            },
        );
        mesh.next_id += 1;
    }
    validate(&mesh).unwrap();
    let faces = mesh.faces.keys().copied().collect();
    (mesh, faces)
}

fn request(mesh: &PolyMesh, faces: &[FaceId], rows: u32, closed: bool, channel: u32) -> Operation {
    let seed = &mesh.faces[&faces[0]];
    let start_edge = [seed.vertices[0], seed.vertices[1]].map(|v| mesh.vertices[&v].map(f64::from));
    let seam_path = if closed {
        (0..=rows as usize)
            .map(|row| mesh.vertices[&VertexId((row * 4 + 1) as u64)].map(f64::from))
            .collect()
    } else {
        vec![]
    };
    Operation::Game(GameOperation::Edit {
        faces: faces.to_vec(),
        edit: Edit::UnfoldUvStrip {
            channel,
            texture_size: [1024, 512],
            pixels_per_unit: 64.,
            start_edge,
            anchor: start_edge[0],
            seam_edge: None,
            rows,
            seam_path,
        },
    })
}

fn edit(op: &mut Operation) -> &mut Edit {
    match op {
        Operation::Game(GameOperation::Edit { edit, .. }) => edit,
        _ => unreachable!(),
    }
}

#[test]
fn rectangular_bands_preserve_metric_pin_and_shared_corners() {
    for closed in [false, true] {
        for channel in [0, 1] {
            let (before, faces) = band(closed, &[1.; 4]);
            let op = request(&before, &faces, 3, closed, channel);
            let after = evaluate_reference(&plan(&before, &op).unwrap()).unwrap();
            validate(&after).unwrap();
            let get_uv = |m: &PolyMesh, id: FaceId| {
                if channel == 0 {
                    m.faces[&id].corner_uvs.clone()
                } else {
                    m.game_attributes.uv1[&id].clone()
                }
            };
            assert_eq!(get_uv(&after, faces[0])[0], get_uv(&before, faces[0])[0]);
            let mut copies: BTreeMap<VertexId, Vec<[f32; 2]>> = BTreeMap::new();
            for &id in &faces {
                let face = &after.faces[&id];
                let uv = get_uv(&after, id);
                for i in 0..4 {
                    copies.entry(face.vertices[i]).or_default().push(uv[i]);
                    for j in i + 1..4 {
                        let a = before.vertices[&face.vertices[i]].map(f64::from);
                        let b = before.vertices[&face.vertices[j]].map(f64::from);
                        let world = (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt();
                        let pixels = ((1024. * f64::from(uv[i][0] - uv[j][0])).powi(2)
                            + (512. * f64::from(uv[i][1] - uv[j][1])).powi(2))
                        .sqrt();
                        assert!(
                            (pixels - world * 64.).abs() < 0.0001,
                            "face {id:?}, corners {i}/{j}: {pixels} vs {}",
                            world * 64.
                        );
                    }
                }
            }
            for (v, uv) in copies {
                let distinct: BTreeSet<_> = uv.iter().map(|p| p.map(f32::to_bits)).collect();
                assert_eq!(
                    distinct.len(),
                    if closed && (v.0 - 1) % 4 == 0 { 2 } else { 1 },
                    "{v:?}"
                );
            }
            let report =
                game::uv_diagnostics::inspect(&after, &faces, channel, [1024, 512]).unwrap();
            assert!(report.overlaps.is_empty());
            let mut restored = after.clone();
            restored.edges = before.edges.clone();
            for &id in &faces {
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
            assert_eq!(
                after.edges.values().filter(|e| e.seam).count(),
                if closed { 3 } else { 0 }
            );
        }
    }
}

#[test]
fn closed_band_seam_requires_exact_widened_physical_row_vertices() {
    let (mesh, faces) = band(true, &[1.; 4]);
    let base = request(&mesh, &faces, 3, true, 0);
    for case in 0..6 {
        let mut op = base.clone();
        if let Edit::UnfoldUvStrip {
            seam_path,
            seam_edge,
            rows,
            ..
        } = edit(&mut op)
        {
            match case {
                0 => {
                    seam_path.pop();
                }
                1 => {
                    seam_path[1][1] = 0.8_f64;
                } // differs from widened stored f32
                2 => {
                    seam_path.swap(1, 2);
                }
                3 => {
                    *seam_edge = Some([seam_path[0], seam_path[1]]);
                }
                4 => {
                    *rows = 0;
                }
                _ => {
                    *rows = 2;
                }
            }
        }
        let snapshot = mesh.clone();
        assert!(plan(&mesh, &op).is_err(), "case {case}");
        assert_eq!(mesh, snapshot);
    }
}

#[test]
fn missing_panel_is_not_a_rectangular_band() {
    let (mesh, mut faces) = band(false, &[1.; 4]);
    faces.remove(4);
    assert!(plan(&mesh, &request(&mesh, &faces, 3, false, 0)).is_err());
}

#[test]
fn constant_taper_unfolds_with_either_seam_direction() {
    let (mesh, faces) = band(true, &[2., 1.75, 1.5, 1.25]);
    let mut op = request(&mesh, &faces, 3, true, 0);
    let forward = evaluate_reference(&plan(&mesh, &op).unwrap()).unwrap();
    if let Edit::UnfoldUvStrip { seam_path, .. } = edit(&mut op) {
        seam_path.reverse();
    }
    assert_eq!(
        forward,
        evaluate_reference(&plan(&mesh, &op).unwrap()).unwrap()
    );
}

#[test]
fn changing_slope_quad_shoulder_reports_pixel_holonomy_and_rejects_atomically() {
    let (mesh, faces) = band(true, &[2., 1.5, 1.5]);
    let before = mesh.clone();
    let error = plan(&mesh, &request(&mesh, &faces, 2, true, 0))
        .unwrap_err()
        .to_string();
    let (_, conflict) = error
        .split_once("UV path conflict from face ")
        .expect(&error);
    let (from, conflict) = conflict.split_once(" to face ").unwrap();
    let (to, conflict) = conflict.split_once(", vertex ").unwrap();
    let (vertex, conflict) = conflict.split_once(": discrepancy ").unwrap();
    let (distance, _) = conflict
        .split_once(" pixels exceeds tolerance 0.0001 pixels")
        .unwrap();
    assert_ne!(from, to);
    assert!(faces.contains(&FaceId(from.parse().unwrap())));
    assert!(faces.contains(&FaceId(to.parse().unwrap())));
    assert!(
        mesh.vertices
            .contains_key(&VertexId(vertex.parse().unwrap()))
    );
    assert!(distance.parse::<f64>().unwrap() > 0.0001);
    assert_eq!(mesh, before);
}
