use mesh_model::{
    game::{self, Edit, GameOperation, Surface},
    *,
};

fn eval(mesh: &PolyMesh, operation: Operation) -> PolyMesh {
    evaluate_reference(&plan(mesh, &operation).unwrap()).unwrap()
}

// A square mounting hole in a rotated panel; the rightmost column is outside
// the edit domain but shares its vertices and edges with the selected ring.
fn panel() -> (PolyMesh, Vec<FaceId>) {
    let mut mesh = eval(
        &PolyMesh::default(),
        Operation::Game(GameOperation::Create {
            surface: Surface::Grid {
                size: [4., 3.],
                divisions: [4, 3],
            },
            origin: [0.; 3],
            material: 7,
        }),
    );
    for p in mesh.vertices.values_mut() {
        p[0] += 2.;
        p[1] += 1.5;
    }
    let center = |face: &PolyFace| {
        let mut p = [0.; 2];
        for v in &face.vertices {
            for (k, x) in p.iter_mut().enumerate() {
                *x += mesh.vertices[v][k] / face.vertices.len() as f32;
            }
        }
        p
    };
    let hole = *mesh
        .faces
        .iter()
        .find(|(_, face)| center(face) == [1.5, 1.5])
        .unwrap()
        .0;
    let faces = mesh
        .faces
        .iter()
        .filter(|(id, face)| **id != hole && center(face)[0] < 3.)
        .map(|(&id, _)| id)
        .collect::<Vec<_>>();
    mesh = eval(&mesh, Operation::DeleteFaces { faces: vec![hole] });
    assert_eq!(faces.len(), 8);
    assert_eq!(mesh.faces.len(), 11);
    for (&id, face) in &mut mesh.faces {
        face.shading = FaceShading::Smooth;
        face.corner_uvs = face
            .vertices
            .iter()
            .map(|v| {
                let p = mesh.vertices[v];
                [0.25 + p[0] * 0.5, 0.375 + p[1] * 0.25]
            })
            .collect();
        mesh.game_attributes.uv1.insert(id, face.corner_uvs.clone());
        mesh.game_attributes
            .colors
            .insert(id, vec![[0.2, 0.4, 0.6, 1.]; 4]);
    }
    for edge in mesh.edges.values_mut() {
        edge.crease = 0.375;
    }
    for p in mesh.vertices.values_mut() {
        *p = [0.8 * p[0], p[1], 0.6 * p[0]];
    }
    validate(&mesh).unwrap();
    (mesh, faces)
}

fn pixel_stretch(mesh: &PolyMesh, faces: &[FaceId], channel: u32) -> Vec<f64> {
    let mut pixels = mesh.clone();
    for &id in faces {
        let uv = if channel == 0 {
            &mut pixels.faces.get_mut(&id).unwrap().corner_uvs
        } else {
            pixels.game_attributes.uv1.get_mut(&id).unwrap()
        };
        for p in uv {
            p[0] *= 1024.;
            p[1] *= 512.;
        }
    }
    game::uv_diagnostics::inspect(&pixels, faces, channel, [1024, 512])
        .unwrap()
        .triangles
        .iter()
        .map(|t| t.stretch_max.unwrap() / t.stretch_min.unwrap())
        .collect()
}

fn operation(faces: &[FaceId], channel: u32) -> Operation {
    Operation::Game(GameOperation::Edit {
        faces: faces.to_vec(),
        edit: Edit::StraightenPlanarUv {
            channel,
            texture_size: [1024, 512],
            pixels_per_unit: 64.,
            direction_edge: [[0.; 3], [f64::from(0.8_f32), 0., f64::from(0.6_f32)]],
            anchor: [0.; 3],
        },
    })
}

#[test]
fn rotated_panel_hole_straightens_at_fixed_density_and_preserves_every_other_field() {
    for channel in [0, 1] {
        let (before, faces) = panel();
        for ratio in pixel_stretch(&before, &faces, channel) {
            assert!((ratio - 4.).abs() < 1e-5);
        }
        let after = eval(&before, operation(&faces, channel));
        validate(&after).unwrap();
        let report = game::uv_diagnostics::inspect(&after, &faces, channel, [1024, 512]).unwrap();
        assert!(report.overlaps.is_empty());
        for t in &report.triangles {
            assert!((t.stretch_max.unwrap() / t.stretch_min.unwrap() - 2.).abs() < 1e-5);
            assert!((t.texels_per_unit - 64.).abs() < 1e-4);
        }
        for ratio in pixel_stretch(&after, &faces, channel) {
            assert!((ratio - 1.).abs() < 1e-5);
        }
        let mut restored = after.clone();
        for &id in &faces {
            let face = &after.faces[&id];
            let uv = if channel == 0 {
                &face.corner_uvs
            } else {
                &after.game_attributes.uv1[&id]
            };
            for (v, uv) in face.vertices.iter().zip(uv) {
                let p = after.vertices[v];
                let x = f64::from(p[0]) / 0.8;
                let expected = [0.25 + x / 16., 0.375 + f64::from(p[1]) / 8.];
                for k in 0..2 {
                    assert!((f64::from(uv[k]) - expected[k]).abs() < 1e-6);
                }
                if p == [0.; 3] {
                    assert_eq!(*uv, [0.25, 0.375]);
                }
            }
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
        // Restoring just the edited channel must recover the exact source:
        // topology (including hole), positions, neighbors, materials, shading,
        // colors, creases, seams, other channel, and allocation state.
        assert_eq!(restored, before);
    }
}

#[test]
fn folded_nonplanar_and_disconnected_domains_reject_without_mutation() {
    let (source, faces) = panel();
    let mut folded = source.clone();
    // Fold the right side in UV space, preserving shared corner UVs and
    // the selected edge and anchor. Both sides retain nonzero triangle areas.
    for id in &faces {
        let f = folded.faces.get_mut(id).unwrap();
        for uv in &mut f.corner_uvs {
            if uv[0] > 1.25 {
                uv[0] = 2.5 - uv[0];
            }
        }
    }
    // Bend an entire strip about its shared edge. Individual faces stay planar.
    let mut nonplanar = source.clone();
    for position in nonplanar.vertices.values_mut() {
        if position[0] > 1.6 {
            position[2] += (position[0] - 1.6) * 0.25;
        }
    }
    for mesh in [folded, nonplanar] {
        let before = mesh.clone();
        assert!(plan(&mesh, &operation(&faces, 0)).is_err());
        assert_eq!(mesh, before);
    }
    let isolated = faces
        .iter()
        .copied()
        .find(|a| {
            source.faces[a]
                .vertices
                .iter()
                .all(|v| !source.faces[&faces[0]].vertices.contains(v))
        })
        .unwrap();
    assert!(plan(&source, &operation(&[faces[0], isolated], 0)).is_err());
}

#[test]
fn authored_direction_coordinates_are_not_rounded_to_source_vertices() {
    let (mesh, faces) = panel();
    let mut request = operation(&faces, 0);
    if let Operation::Game(GameOperation::Edit {
        edit: Edit::StraightenPlanarUv { direction_edge, .. },
        ..
    }) = &mut request
    {
        direction_edge[1] = [0.8_f64, 0., 0.6_f64];
    }
    assert!(plan(&mesh, &request).is_err());
}

#[test]
fn subpixel_roundoff_cannot_silently_change_the_requested_density() {
    let (mesh, faces) = panel();
    let mut request = operation(&faces, 0);
    if let Operation::Game(GameOperation::Edit {
        edit: Edit::StraightenPlanarUv {
            pixels_per_unit, ..
        },
        ..
    }) = &mut request
    {
        *pixels_per_unit = 0.000045;
    }
    assert!(
        plan(&mesh, &request)
            .unwrap_err()
            .to_string()
            .contains("relative tolerance")
    );
}

#[test]
fn interior_mesh_edge_sets_positive_u() {
    let (mesh, faces) = panel();
    let mut request = operation(&faces, 0);
    // At x=1, the y=0..1 segment is shared by two selected cells.
    let start = [f64::from(0.8_f32), 0., f64::from(0.6_f32)];
    let end = [start[0], 1., start[2]];
    if let Operation::Game(GameOperation::Edit {
        edit: Edit::StraightenPlanarUv { direction_edge, .. },
        ..
    }) = &mut request
    {
        *direction_edge = [start, end];
    }
    let after = eval(&mesh, request);
    let uv_at = |point| {
        faces
            .iter()
            .find_map(|id| {
                let face = &after.faces[id];
                face.vertices
                    .iter()
                    .position(|v| after.vertices[v].map(f64::from) == point)
                    .map(|corner| face.corner_uvs[corner])
            })
            .unwrap()
    };
    let (a, b) = (uv_at(start), uv_at(end));
    assert_eq!(b, [a[0] + 0.0625, a[1]]);
}
