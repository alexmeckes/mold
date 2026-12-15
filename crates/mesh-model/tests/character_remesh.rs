use mesh_model::{character_remesh::*, character_topology::ReferenceSurface, *};
fn import(text: &str) -> PolyMesh {
    obj::import_obj(text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh
}
fn fields(mut mesh: PolyMesh) -> PolyMesh {
    for (&id, f) in &mut mesh.faces {
        f.material = 7;
        f.shading = FaceShading::Smooth;
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| [mesh.vertices[v][0], mesh.vertices[v][1]])
            .collect();
        mesh.game_attributes.uv1.insert(
            id,
            f.corner_uvs.iter().map(|uv| uv.map(|x| x * 0.25)).collect(),
        );
        mesh.game_attributes
            .colors
            .insert(id, vec![[0.2, 0.4, 0.6, 1.]; 3]);
    }
    for e in mesh.edges.values_mut() {
        e.seam = false;
    }
    mesh
}
fn grid(xs: &[f32], ny: usize) -> PolyMesh {
    let nx = xs.len();
    let mut text = String::new();
    for y in 0..=ny {
        for x in xs {
            text.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for y in 0..ny {
        for x in 0..nx - 1 {
            let a = y * nx + x + 1;
            let b = a + 1;
            let c = b + nx;
            let d = a + nx;
            text.push_str(&format!("f {a} {b} {c}\nf {a} {c} {d}\n"));
        }
    }
    fields(import(&text))
}
fn reference() -> ReferenceSurface {
    let mesh = import("v -10 -10 0\nv 10 -10 0\nv 10 10 0\nv -10 10 0\nf 1 2 3 4\n");
    ReferenceSurface {
        faces: mesh.faces.keys().copied().collect(),
        mesh,
        max_distance: 1.,
    }
}
fn params(target_length: f32) -> RemeshParams {
    RemeshParams {
        target_length,
        iterations: 1,
        max_edits: 1,
        relaxation: 0.,
        quality: None,
    }
}
fn area(mesh: &PolyMesh) -> f64 {
    triangulate(mesh)
        .unwrap()
        .mesh
        .triangles
        .iter()
        .map(|tri| {
            let t = tri.map(|i| triangulate(mesh).unwrap().mesh.positions[i as usize]);
            let ax = f64::from(t[1][0] - t[0][0]);
            let ay = f64::from(t[1][1] - t[0][1]);
            let bx = f64::from(t[2][0] - t[0][0]);
            let by = f64::from(t[2][1] - t[0][1]);
            (ax * by - ay * bx) * 0.5
        })
        .sum()
}
#[test]
fn long_interior_edge_splits_with_exact_fields_and_fixed_boundary() {
    let mesh = grid(&[0., 1., 2.], 2);
    let faces: Vec<_> = mesh.faces.keys().copied().collect();
    let result = build_with_report(&mesh, &faces, &[], &reference(), &params(0.9)).unwrap();
    let out = evaluate_reference(&result.plan).unwrap();
    assert_eq!(result.report.splits, 1);
    assert_eq!(result.report.collapses, 0);
    assert!(result.report.budget_exhausted);
    assert!(!result.report.converged);
    assert_eq!(out.faces.len(), mesh.faces.len() + 2);
    assert_eq!(out.vertices.len(), mesh.vertices.len() + 1);
    assert!((area(&out) - 4.).abs() < 1e-7);
    assert_eq!(
        out,
        evaluate_reference(&build(&mesh, &faces, &[], &reference(), &params(0.9)).unwrap())
            .unwrap()
    );
    for &id in &result.plan.edge_roles["protected"] {
        assert_eq!(out.edges[&id], mesh.edges[&id]);
        for v in out.edges[&id].vertices {
            assert_eq!(out.vertices[&v], mesh.vertices[&v]);
        }
    }
    for (&id, f) in &out.faces {
        assert_eq!(f.material, 7);
        assert_eq!(f.shading, FaceShading::Smooth);
        for (i, v) in f.vertices.iter().enumerate() {
            assert_eq!(f.corner_uvs[i], [out.vertices[v][0], out.vertices[v][1]]);
            assert_eq!(
                out.game_attributes.uv1[&id][i],
                f.corner_uvs[i].map(|x| x * 0.25)
            );
            assert_eq!(out.game_attributes.colors[&id][i], [0.2, 0.4, 0.6, 1.]);
        }
        assert!(
            result.plan.provenance[&id]
                .iter()
                .all(|f| faces.contains(f))
        );
    }
}
#[test]
fn short_interior_edge_collapses_with_link_condition_and_field_transfer() {
    let mesh = grid(&[0., 1., 1.9, 2.1, 3., 4.], 4);
    let faces: Vec<_> = mesh.faces.keys().copied().collect();
    let result = build_with_report(&mesh, &faces, &[], &reference(), &params(1.1)).unwrap();
    let out = evaluate_reference(&result.plan).unwrap();
    assert_eq!(result.report.splits, 0);
    assert_eq!(result.report.collapses, 1);
    assert_eq!(out.vertices.len(), mesh.vertices.len() - 1);
    assert_eq!(out.faces.len(), mesh.faces.len() - 2);
    assert!((area(&out) - 16.).abs() < 1e-6);
    assert!(out.vertices.values().any(|&p| p == [2., 1., 0.]));
    for f in out.faces.values() {
        for (i, v) in f.vertices.iter().enumerate() {
            assert_eq!(f.corner_uvs[i], [out.vertices[v][0], out.vertices[v][1]]);
        }
    }
    validate(&out).unwrap();
}
fn fan() -> PolyMesh {
    fields(import(
        "v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nv 0.2 0.1 0\nf 1 2 5\nf 2 3 5\nf 3 4 5\nf 4 1 5\n",
    ))
}
#[test]
fn tangential_redistribution_keeps_boundary_and_fields_and_obeys_user_pins() {
    let mesh = fan();
    let faces: Vec<_> = mesh.faces.keys().copied().collect();
    let center = *mesh.vertices.iter().find(|(_, p)| p[0] == 0.2).unwrap().0;
    let mut p = params(1.4);
    p.relaxation = 0.5;
    let result = build_with_report(&mesh, &faces, &[], &reference(), &p).unwrap();
    let out = evaluate_reference(&result.plan).unwrap();
    assert_eq!(result.report.splits, 0);
    assert_eq!(result.report.collapses, 0);
    assert_eq!(result.report.moved_vertices, 1);
    assert_eq!(out.vertices[&center], [0.1, 0.05, 0.]);
    for (&id, &position) in &mesh.vertices {
        if id != center {
            assert_eq!(out.vertices[&id], position);
        }
    }
    assert_eq!(out.faces, mesh.faces);
    assert_eq!(out.game_attributes, mesh.game_attributes);
    let pinned = build_with_report(&mesh, &faces, &[center], &reference(), &p).unwrap();
    assert_eq!(evaluate_reference(&pinned.plan).unwrap(), mesh);
    assert!(!pinned.report.changed);
    assert_eq!(pinned.report.moved_vertices, 0);
    assert!(!pinned.report.converged);
    assert_eq!(pinned.report.remaining_long_edges, 4);
}
#[test]
fn seams_creases_materials_and_corner_discontinuities_protect_endpoints() {
    let original = fan();
    let center = *original
        .vertices
        .iter()
        .find(|(_, p)| p[0] == 0.2)
        .unwrap()
        .0;
    let faces: Vec<_> = original.faces.keys().copied().collect();
    let edge = *original
        .edges
        .iter()
        .find(|(_, e)| e.vertices.contains(&center))
        .unwrap()
        .0;
    let owner = *original
        .faces
        .iter()
        .find(|(_, f)| {
            original.edges[&edge]
                .vertices
                .iter()
                .all(|v| f.vertices.contains(v))
        })
        .unwrap()
        .0;
    let mut p = params(1.4);
    p.relaxation = 0.5;
    for mode in 0..6 {
        let mut mesh = original.clone();
        match mode {
            0 => mesh.edges.get_mut(&edge).unwrap().seam = true,
            1 => mesh.edges.get_mut(&edge).unwrap().crease = 0.5,
            2 => mesh.faces.get_mut(&owner).unwrap().material = 99,
            3 => mesh.faces.get_mut(&owner).unwrap().corner_uvs[0][0] += 0.1,
            4 => {
                mesh.game_attributes.uv1.remove(&owner);
            }
            _ => {
                mesh.game_attributes.colors.get_mut(&owner).unwrap()[0][0] += 0.1;
            }
        }
        let result = build_with_report(&mesh, &faces, &[], &reference(), &p).unwrap();
        assert_eq!(
            evaluate_reference(&result.plan).unwrap(),
            mesh,
            "mode {mode}"
        );
        assert!(result.plan.vertex_roles["pinned"].contains(&center));
    }
}
#[test]
fn partial_patch_preserves_unselected_faces_and_rejects_invalid_domains_atomically() {
    let mesh = grid(&[0., 1., 2.], 2);
    let before = mesh.clone();
    let faces: Vec<_> = mesh.faces.keys().copied().collect();
    let result = build_with_report(&mesh, &faces[..2], &[], &reference(), &params(0.9)).unwrap();
    let out = evaluate_reference(&result.plan).unwrap();
    for id in &faces[2..] {
        assert_eq!(out.faces[id], mesh.faces[id]);
    }
    assert!(build(&mesh, &[], &[], &reference(), &params(1.)).is_err());
    assert!(build(&mesh, &[faces[0], faces[0]], &[], &reference(), &params(1.)).is_err());
    assert!(
        build(
            &mesh,
            &[faces[0], *faces.last().unwrap()],
            &[],
            &reference(),
            &params(1.)
        )
        .is_err()
    );
    assert!(
        build(
            &mesh,
            &faces,
            &[VertexId(u64::MAX)],
            &reference(),
            &params(1.)
        )
        .is_err()
    );
    assert!(build(&mesh, &faces, &[], &reference(), &params(f32::NAN)).is_err());
    let target = reference();
    assert!(build(&target.mesh, &target.faces, &[], &target, &params(1.)).is_err());
    let mut wrong = reference();
    for p in wrong.mesh.vertices.values_mut() {
        p[2] = 0.5;
    }
    assert!(build(&mesh, &faces, &[], &wrong, &params(1.)).is_err());
    assert_eq!(mesh, before);
}
#[test]
fn already_sized_patch_returns_honest_unchanged_convergence_report() {
    let mesh = fields(import("v 0 0 0\nv 1 0 0\nv 0.5 0.8660254 0\nf 1 2 3\n"));
    let faces: Vec<_> = mesh.faces.keys().copied().collect();
    let result = build_with_report(&mesh, &faces, &[], &reference(), &params(1.)).unwrap();
    assert!(!result.report.changed);
    assert!(result.report.converged);
    assert!(!result.report.budget_exhausted);
    assert_eq!(evaluate_reference(&result.plan).unwrap(), mesh);
}

#[test]
fn reference_membership_and_local_scale_limit_reject_false_correspondence() {
    let mesh = fan();
    let faces: Vec<_> = mesh.faces.keys().copied().collect();
    let mut shifted = mesh.clone();
    for p in shifted.vertices.values_mut() {
        p[2] = 0.0001;
    }
    // A large target must not permit a large off-surface error for small local triangles.
    assert!(build(&shifted, &faces, &[], &reference(), &params(1e6)).is_err());
    let layers = import(
        "v -10 -10 0\nv 10 -10 0\nv 10 10 0\nv -10 10 0\nv -10 -10 0.2\nv 10 -10 0.2\nv 10 10 0.2\nv -10 10 0.2\nf 1 2 3 4\nf 5 6 7 8\n",
    );
    let ids: Vec<_> = layers.faces.keys().copied().collect();
    let mut target = ReferenceSurface {
        mesh: layers,
        faces: vec![ids[0]],
        max_distance: 0.5,
    };
    let mut p = params(1.4);
    p.relaxation = 0.5;
    let result = build_with_report(&mesh, &faces, &[], &target, &p).unwrap();
    assert!(
        evaluate_reference(&result.plan)
            .unwrap()
            .vertices
            .values()
            .all(|p| p[2] == 0.)
    );
    target.faces = vec![ids[1]];
    assert!(build(&mesh, &faces, &[], &target, &p).is_err());
    target.max_distance = 0.1;
    assert!(build(&mesh, &faces, &[], &target, &p).is_err());
    p.max_edits = 257;
    assert!(build(&mesh, &faces, &[], &reference(), &p).is_err());
    p.max_edits = 1;
    p.iterations = 17;
    assert!(build(&mesh, &faces, &[], &reference(), &p).is_err());
}

fn density(mesh: &PolyMesh, value: impl Fn([f32; 3]) -> f32) -> DensityRemeshParams {
    DensityRemeshParams {
        target_lengths: mesh
            .vertices
            .iter()
            .map(|(&vertex, &p)| VertexTargetLength {
                vertex,
                target_length: value(p),
            })
            .collect(),
        iterations: 1,
        max_edits: 256,
        relaxation: 0.,
        quality: None,
    }
}
#[test]
fn uniform_density_is_exactly_the_existing_uniform_algorithm() {
    let mesh = grid(&[0., 1., 2.], 2);
    let faces: Vec<_> = mesh.faces.keys().copied().collect();
    let mut p = density(&mesh, |_| 0.9);
    p.max_edits = 1;
    let result = build_density_with_report(&mesh, &faces, &[], &reference(), &p).unwrap();
    let old = build_with_report(&mesh, &faces, &[], &reference(), &params(0.9)).unwrap();
    assert_eq!(
        evaluate_reference(&result.plan).unwrap(),
        evaluate_reference(&old.plan).unwrap()
    );
    assert_eq!(result.report.remesh, old.report);
    assert!(
        result
            .report
            .target_lengths
            .iter()
            .all(|v| v.target_length == 0.9)
    );
    assert_eq!(
        result.report.violations.len(),
        old.report.remaining_long_edges + old.report.remaining_short_edges
    );
}
#[test]
fn authored_density_refines_fine_region_and_reports_fixed_coarse_boundaries() {
    let mesh = grid(&[0., 1., 2., 3., 4., 5., 6.], 4);
    let faces: Vec<_> = mesh.faces.keys().copied().collect();
    let p = density(&mesh, |p| if p[0] <= 2. { 0.7 } else { 1.25 });
    let result = build_density_with_report(&mesh, &faces, &[], &reference(), &p).unwrap();
    let out = evaluate_reference(&result.plan).unwrap();
    let inserted = &result.plan.vertex_roles["inserted"];
    assert!(!inserted.is_empty());
    assert!(inserted.iter().all(|v| out.vertices[v][0] < 3.));
    assert!((area(&out) - 24.).abs() < 1e-6);
    assert!(result.report.violations.iter().any(|v| v.protected));
    for &v in &result.plan.vertex_roles["pinned"] {
        assert_eq!(out.vertices[&v], mesh.vertices[&v]);
    }
    assert_eq!(result.report.target_lengths.len(), out.vertices.len());
    validate(&out).unwrap();
}
#[test]
fn split_and_collapse_interpolate_authored_scalar_field() {
    for (mesh, max_edits) in [
        (grid(&[0., 1., 2.], 2), 1),
        (grid(&[0., 1., 1.9, 2.1, 3., 4.], 4), 1),
    ] {
        let faces: Vec<_> = mesh.faces.keys().copied().collect();
        let mut p = density(&mesh, |p| {
            if mesh.vertices.len() < 20 {
                0.7 + 0.1 * p[0]
            } else {
                1.05 + 0.01 * p[0]
            }
        });
        p.max_edits = max_edits;
        let result = build_density_with_report(&mesh, &faces, &[], &reference(), &p).unwrap();
        assert_eq!(
            result.report.remesh.splits + result.report.remesh.collapses,
            1
        );
        let out = evaluate_reference(&result.plan).unwrap();
        for value in result.report.target_lengths {
            let x = out.vertices[&value.vertex][0];
            let expected = if mesh.vertices.len() < 20 {
                0.7 + 0.1 * x
            } else {
                1.05 + 0.01 * x
            };
            assert!((value.target_length - expected).abs() < 2e-7);
        }
    }
}
#[test]
fn density_field_requires_exact_distinct_positive_patch_coverage() {
    let mesh = fan();
    let before = mesh.clone();
    let faces: Vec<_> = mesh.faces.keys().copied().collect();
    let original = density(&mesh, |_| 1.);
    let mut p = original.clone();
    p.target_lengths.pop();
    assert!(build_density(&mesh, &faces, &[], &reference(), &p).is_err());
    let mut p = original.clone();
    p.target_lengths.push(p.target_lengths[0].clone());
    assert!(build_density(&mesh, &faces, &[], &reference(), &p).is_err());
    let mut p = original.clone();
    p.target_lengths[0].target_length = f32::NAN;
    assert!(build_density(&mesh, &faces, &[], &reference(), &p).is_err());
    assert_eq!(mesh, before);
}

fn flip_patch() -> PolyMesh {
    fields(import(
        "v 0 0 0\nv 1.5 0 0\nv 1.2 1 0\nv 0 1 0\nf 1 2 4\nf 2 3 4\n",
    ))
}
fn flip_policy() -> RemeshQuality {
    RemeshQuality {
        edge_flips: true,
        curvature: None,
    }
}
#[test]
fn quality_flip_improves_minimum_angle_without_moving_vertices_or_fields() {
    let mesh = flip_patch();
    let faces: Vec<_> = mesh.faces.keys().copied().collect();
    let mut p = params(1.4);
    let legacy = build_with_report(&mesh, &faces, &[], &reference(), &p).unwrap();
    assert!(!legacy.report.changed);
    assert!(legacy.report.quality.is_none());
    p.quality = Some(flip_policy());
    let result = build_with_report(&mesh, &faces, &[], &reference(), &p).unwrap();
    let out = evaluate_reference(&result.plan).unwrap();
    let quality = result.report.quality.unwrap();
    assert_eq!(quality.flips, 1);
    assert_eq!(
        result.report.splits + result.report.collapses + result.report.moved_vertices as u32,
        0
    );
    assert!(quality.minimum_angle_after > quality.minimum_angle_before + 0.05);
    assert_eq!(out.vertices, mesh.vertices);
    assert!((area(&out) - area(&mesh)).abs() < 1e-7);
    assert!(result.report.budget_exhausted);
    // Short fixed boundary edges still prevent length convergence after a good flip.
    assert!(!result.report.converged);
    for &id in &result.plan.edge_roles["protected"] {
        assert_eq!(out.edges[&id], mesh.edges[&id]);
    }
    for (&id, face) in &out.faces {
        assert_eq!(face.material, 7);
        assert_eq!(face.shading, FaceShading::Smooth);
        for (i, vertex) in face.vertices.iter().enumerate() {
            assert_eq!(
                face.corner_uvs[i],
                [out.vertices[vertex][0], out.vertices[vertex][1]]
            );
            assert_eq!(
                out.game_attributes.uv1[&id][i],
                face.corner_uvs[i].map(|x| x * 0.25)
            );
            assert_eq!(out.game_attributes.colors[&id][i], [0.2, 0.4, 0.6, 1.]);
        }
        assert_eq!(
            result.plan.provenance[&id]
                .iter()
                .copied()
                .collect::<std::collections::BTreeSet<_>>(),
            faces.iter().copied().collect()
        );
    }
    validate(&out).unwrap();
}
#[test]
fn quality_flips_preserve_every_protected_diagonal_and_optional_channel_membership() {
    for protection in 0..9 {
        let mut mesh = flip_patch();
        let faces: Vec<_> = mesh.faces.keys().copied().collect();
        let edge = *mesh
            .edges
            .iter()
            .find(|(_, edge)| {
                faces.iter().all(|id| {
                    edge.vertices
                        .iter()
                        .all(|v| mesh.faces[id].vertices.contains(v))
                })
            })
            .unwrap()
            .0;
        let shared = mesh.edges[&edge].vertices[0];
        let corner = mesh.faces[&faces[1]]
            .vertices
            .iter()
            .position(|v| *v == shared)
            .unwrap();
        match protection {
            0 => mesh.edges.get_mut(&edge).unwrap().seam = true,
            1 => mesh.edges.get_mut(&edge).unwrap().crease = 0.5,
            2 => mesh.faces.get_mut(&faces[1]).unwrap().material = 8,
            3 => mesh.faces.get_mut(&faces[1]).unwrap().shading = FaceShading::Flat,
            4 => mesh.faces.get_mut(&faces[1]).unwrap().corner_uvs[corner][0] += 0.1,
            5 => mesh.game_attributes.uv1.get_mut(&faces[1]).unwrap()[corner][0] += 0.1,
            6 => mesh.game_attributes.colors.get_mut(&faces[1]).unwrap()[corner][0] += 0.1,
            7 => {
                mesh.game_attributes.uv1.remove(&faces[1]);
            }
            _ => {
                mesh.game_attributes.colors.remove(&faces[1]);
            }
        }
        let mut p = params(1.4);
        p.quality = Some(flip_policy());
        let result = build_with_report(&mesh, &faces, &[], &reference(), &p).unwrap();
        assert_eq!(result.report.quality.unwrap().flips, 0);
        assert!(!result.report.changed);
        assert_eq!(evaluate_reference(&result.plan).unwrap(), mesh);
    }
}
#[test]
fn equal_angle_diagonal_is_not_flipped_and_old_params_roundtrip_without_quality() {
    let mesh = grid(&[0., 1.], 1);
    let faces: Vec<_> = mesh.faces.keys().copied().collect();
    let mut p = params(1.1);
    let encoded = serde_json::to_value(&p).unwrap();
    assert!(encoded.get("quality").is_none());
    assert_eq!(serde_json::from_value::<RemeshParams>(encoded).unwrap(), p);
    p.quality = Some(flip_policy());
    let result = build_with_report(&mesh, &faces, &[], &reference(), &p).unwrap();
    assert_eq!(result.report.quality.unwrap().flips, 0);
    assert!(!result.report.changed);
}
fn curved_reference() -> ReferenceSurface {
    let mesh = fields(import(
        "v 0 0 0\nv 1 0 0\nv 0 1 0\nv 0 -1 1\nf 1 2 3\nf 2 1 4\n",
    ));
    ReferenceSurface {
        faces: mesh.faces.keys().copied().collect(),
        mesh,
        max_distance: 1.,
    }
}
fn curvature_policy() -> RemeshQuality {
    RemeshQuality {
        edge_flips: false,
        curvature: Some(CurvatureSizing {
            min_target_length: 0.1,
            max_target_length: 2.,
            max_normal_angle: 0.1,
        }),
    }
}
#[test]
fn curvature_refines_from_frozen_selected_reference_and_never_coarsens_authored_targets() {
    let reference = curved_reference();
    let mesh = &reference.mesh;
    let mut p = params(2.);
    let legacy = build_with_report(mesh, &reference.faces, &[], &reference, &p).unwrap();
    assert!(!legacy.report.changed);
    p.quality = Some(curvature_policy());
    let result = build_with_report(mesh, &reference.faces, &[], &reference, &p).unwrap();
    assert_eq!(result.report.splits, 1);
    assert!(
        result
            .report
            .quality
            .unwrap()
            .target_lengths
            .iter()
            .all(|sample| (sample.target_length - 0.1).abs() < 1e-6)
    );
    let mut authored = density(mesh, |_| 0.05);
    authored.max_edits = 1;
    authored.quality = Some(curvature_policy());
    let result =
        build_density_with_report(mesh, &reference.faces, &[], &reference, &authored).unwrap();
    assert!(
        result
            .report
            .target_lengths
            .iter()
            .all(|sample| sample.target_length == 0.05)
    );
    // Excluding the folded triangle excludes its normal variation from sizing too.
    let flat = fields(import("v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n"));
    let mut selected = reference.clone();
    selected.faces.truncate(1);
    let faces: Vec<_> = flat.faces.keys().copied().collect();
    let result = build_with_report(&flat, &faces, &[], &selected, &p).unwrap();
    assert!(
        result
            .report
            .quality
            .unwrap()
            .target_lengths
            .iter()
            .all(|sample| sample.target_length == 2.)
    );
    assert_eq!(reference, curved_reference());
}
#[test]
fn curvature_settings_reject_invalid_bounds_and_angles() {
    let mesh = fan();
    let faces: Vec<_> = mesh.faces.keys().copied().collect();
    for settings in [
        CurvatureSizing {
            min_target_length: 0.,
            max_target_length: 1.,
            max_normal_angle: 0.1,
        },
        CurvatureSizing {
            min_target_length: 2.,
            max_target_length: 1.,
            max_normal_angle: 0.1,
        },
        CurvatureSizing {
            min_target_length: 0.1,
            max_target_length: f32::INFINITY,
            max_normal_angle: 0.1,
        },
        CurvatureSizing {
            min_target_length: 0.1,
            max_target_length: 1.,
            max_normal_angle: 0.,
        },
        CurvatureSizing {
            min_target_length: 0.1,
            max_target_length: 1.,
            max_normal_angle: 2.,
        },
    ] {
        let mut p = params(1.4);
        p.quality = Some(RemeshQuality {
            edge_flips: false,
            curvature: Some(settings),
        });
        assert!(build(&mesh, &faces, &[], &reference(), &p).is_err());
    }
}
