use mesh_model::{
    conform::{self, AmbiguityPolicy, NormalPolicy, Projection},
    game::{GameOperation, Surface},
    surface_path, *,
};
fn grid(divisions: [u32; 2]) -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Game(GameOperation::Create {
                surface: Surface::Grid {
                    size: [2., 2.],
                    divisions,
                },
                origin: [0.; 3],
                material: 7,
            }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn bent() -> PolyMesh {
    let mut m = grid([2, 1]);
    for p in m.vertices.values_mut() {
        p[2] = 0.4 * p[0].abs();
    }
    for f in m.faces.values_mut() {
        f.shading = shading::FaceShading::Smooth;
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    }
    for e in m.edges.values_mut() {
        e.seam = true;
    }
    m
}
#[test]
fn projection_normals_respect_shading_creases_and_explicit_ambiguity() {
    let mut m = bent();
    let points = [[0., 0., 2.], [1e-7, 0., 2.], [-1e-7, 0., 2.]];
    let projection = Projection::Directional {
        direction: [0., 0., -1.],
    };
    let report = conform::inspect_projection(
        &m,
        &points,
        &projection,
        4.,
        NormalPolicy::InterpolatedSmooth,
        AmbiguityPolicy::Reject,
    )
    .unwrap();
    for sample in report.samples.into_iter().flatten() {
        assert!(sample.normal[0].abs() < 1e-6);
        assert!(!sample.ambiguous);
        assert!((sample.normal[2] - 1.).abs() < 1e-6);
    }
    assert!(
        conform::inspect_projection(
            &m,
            &points[..1],
            &projection,
            4.,
            NormalPolicy::HitTriangle,
            AmbiguityPolicy::Reject
        )
        .is_err()
    );
    for e in m.edges.values_mut() {
        if e.vertices.iter().all(|v| m.vertices[v][0] == 0.) {
            e.crease = 1.;
        }
    }
    assert!(
        conform::inspect_projection(
            &m,
            &points[..1],
            &projection,
            4.,
            NormalPolicy::InterpolatedSmooth,
            AmbiguityPolicy::Reject
        )
        .is_err()
    );
    let r = conform::inspect_projection(
        &m,
        &points[..1],
        &projection,
        4.,
        NormalPolicy::InterpolatedSmooth,
        AmbiguityPolicy::Canonical,
    )
    .unwrap();
    let s = r.samples[0].as_ref().unwrap();
    assert!(s.ambiguous);
    assert!(s.normal_disagreement > 0.5);
    assert!(s.normal[0].abs() > 0.3);
    assert_eq!(s.point, [0.; 3]);
    assert!(
        serde_json::to_string(&r)
            .unwrap()
            .contains("normal_disagreement")
    );
}
fn authored() -> PolyMesh {
    let mut m = grid([2, 2]);
    for (&id, f) in &mut m.faces {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        f.shading = shading::FaceShading::Smooth;
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| {
                let p = m.vertices[v];
                [p[0], p[1]]
            })
            .collect();
        m.game_attributes.uv1.insert(
            id,
            f.vertices
                .iter()
                .map(|v| {
                    let p = m.vertices[v];
                    [p[0] * 2., p[1] * 3.]
                })
                .collect(),
        );
        m.game_attributes
            .colors
            .insert(id, vec![[0.2, 0.4, 0.6, 1.]; 4]);
    }
    for p in m.vertices.values_mut() {
        p[2] = 0.15 * p[0] * p[1];
    }
    m
}
fn path() -> Vec<[f32; 3]> {
    vec![
        [-0.63, -0.57, 2.],
        [0.71, -0.52, 2.],
        [0.66, 0.61, 2.],
        [-0.59, 0.68, 2.],
    ]
}
#[test]
fn projected_curve_traces_all_triangle_crossings_and_real_cut_transfers_charts() {
    let m = authored();
    let faces = m.faces.keys().copied().collect::<Vec<_>>();
    let p = path();
    let report = surface_path::project_path(&m, &faces, &p, true, [0., 0., -1.], 4.).unwrap();
    assert!(report.pieces.len() > 4);
    for s in 0..4 {
        let pieces = report
            .pieces
            .iter()
            .filter(|x| x.segment == s)
            .collect::<Vec<_>>();
        assert_eq!(pieces[0].start_t, 0.);
        assert!((pieces.last().unwrap().end_t - 1.).abs() < 1e-9);
        for ab in pieces.windows(2) {
            for k in 0..3 {
                assert!((ab[0].end[k] - ab[1].start[k]).abs() < 1e-8);
            }
        }
    }
    let out = surface_path::cut(&m, &faces, &p, [0., 0., -1.], 4.).unwrap();
    validate(&out.mesh).unwrap();
    assert!(!out.inside.is_empty());
    assert!(!out.outside.is_empty());
    assert!(out.boundary.len() > 4);
    for (&id, f) in &out.mesh.faces {
        assert_eq!(f.material, 7);
        assert_eq!(f.shading, shading::FaceShading::Smooth);
        assert_eq!(f.vertices.len(), 3);
        assert_eq!(
            out.mesh.game_attributes.colors[&id],
            vec![[0.2, 0.4, 0.6, 1.]; 3]
        );
        for (i, v) in f.vertices.iter().enumerate() {
            let p = out.mesh.vertices[v];
            assert!((f.corner_uvs[i][0] - p[0]).abs() < 1e-6);
            assert!((f.corner_uvs[i][1] - p[1]).abs() < 1e-6);
            let uv = out.mesh.game_attributes.uv1[&id][i];
            assert!((uv[0] - p[0] * 2.).abs() < 1e-6);
            assert!((uv[1] - p[1] * 3.).abs() < 1e-6);
        }
    }
    let inside = out
        .inside
        .iter()
        .copied()
        .collect::<std::collections::BTreeSet<_>>();
    for e in out.boundary {
        let e = &out.mesh.edges[&e];
        assert!(e.seam);
        let owners = out
            .mesh
            .faces
            .iter()
            .filter(|(_, f)| {
                f.vertices.contains(&e.vertices[0]) && f.vertices.contains(&e.vertices[1])
            })
            .map(|(id, _)| inside.contains(id))
            .collect::<Vec<_>>();
        assert_eq!(owners.len(), 2);
        assert!(owners.contains(&true) && owners.contains(&false));
    }
    let planned = evaluate_reference(
        &plan(
            &m,
            &Operation::SurfaceCut {
                faces,
                path: p,
                direction: [0., 0., -1.],
                max_distance: 4.,
            },
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(planned, out.mesh);
}
#[test]
fn surface_paths_reject_nonconvex_outside_grazing_and_short_rays_atomically() {
    let m = authored();
    let saved = m.clone();
    let faces = m.faces.keys().copied().collect::<Vec<_>>();
    let mut p = path();
    p[2] = [0., 0., 2.];
    assert!(surface_path::cut(&m, &faces, &p, [0., 0., -1.], 4.).is_err());
    assert!(surface_path::cut(&m, &faces, &path(), [1., 0., 0.], 4.).is_err());
    assert!(surface_path::cut(&m, &faces, &path(), [0., 0., -1.], 0.1).is_err());
    assert!(
        surface_path::project_path(
            &m,
            &faces,
            &[[-2., 0., 2.], [2., 0., 2.]],
            false,
            [0., 0., -1.],
            4.
        )
        .is_err()
    );
    assert_eq!(m, saved);
}
#[test]
fn cutting_partial_patch_conforms_unselected_neighbors_and_panel_can_use_inside() {
    let mut m = grid([4, 2]);
    for f in m.faces.values_mut() {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    }
    let faces = m
        .faces
        .iter()
        .filter(|(_, f)| f.vertices.iter().map(|v| m.vertices[v][0]).sum::<f32>() > 0.)
        .map(|(id, _)| *id)
        .collect::<Vec<_>>();
    let path = [
        [0.17, -0.63, 2.],
        [0.79, -0.59, 2.],
        [0.76, 0.68, 2.],
        [0.19, 0.61, 2.],
    ];
    let out = surface_path::cut(&m, &faces, &path, [0., 0., -1.], 3.).unwrap();
    validate(&out.mesh).unwrap();
    let panel = mesh_model::surface_region::build(
        &out.mesh,
        &out.inside,
        &mesh_model::surface_region::Spec {
            inset: 0.,
            depth: 0.001,
        },
    )
    .unwrap();
    validate(&panel.mesh).unwrap();
    let used = out
        .mesh
        .faces
        .values()
        .flat_map(|f| f.vertices.iter().copied())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(used.len(), out.mesh.vertices.len());
}
#[test]
fn explicit_conform_rejects_feature_atomically_and_legacy_remains_available() {
    let target = bent();
    let mut source = grid([1, 1]);
    for p in source.vertices.values_mut() {
        p[0] = 0.;
        p[2] = 2. + p[1] * 0.1;
        p[1] *= 0.25;
    }
    // A valid small vertical quad whose vertices all project to the crease.
    let ids = source.vertices.keys().copied().collect::<Vec<_>>();
    let pos = [
        [-0.0000001, -0.3, 2.],
        [0., -0.3, 2.2],
        [-0.0000001, 0.3, 2.],
        [0., 0.3, 2.2],
    ];
    for (id, p) in ids.iter().zip(pos) {
        source.vertices.insert(*id, p);
    }
    for f in source.faces.values_mut() {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    }
    let saved = source.clone();
    let make = |normal_policy, ambiguity| Operation::ConformSurface {
        vertices: ids.clone(),
        target: Box::new(target.clone()),
        projection: Projection::Directional {
            direction: [0., 0., -1.],
        },
        max_distance: 4.,
        offset: 0.1,
        miss: conform::MissPolicy::Reject,
        normal_policy,
        ambiguity,
    };
    let error = plan(
        &source,
        &make(NormalPolicy::HitTriangle, AmbiguityPolicy::Reject),
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("vertex"));
    assert!(error.contains("ambiguity"));
    assert_eq!(source, saved);
}
#[test]
fn convex_contour_segment_touching_concave_patch_boundary_rejects() {
    let m = grid([3, 3]);
    let removed = m
        .faces
        .iter()
        .filter(|(_, f)| {
            let x = f.vertices.iter().map(|v| m.vertices[v][0]).sum::<f32>() / 4.;
            let y = f.vertices.iter().map(|v| m.vertices[v][1]).sum::<f32>() / 4.;
            x.abs() < 0.1 && y > 0.5
        })
        .map(|(id, _)| *id)
        .collect();
    let m =
        evaluate_reference(&plan(&m, &Operation::DeleteFaces { faces: removed }).unwrap()).unwrap();
    let faces = m.faces.keys().copied().collect::<Vec<_>>();
    let p = [
        [-0.63, -0.6, 2.],
        [0.63, -0.6, 2.],
        [0.63, 1. / 3., 2.],
        [-0.63, 1. / 3., 2.],
    ];
    let error = surface_path::cut(&m, &faces, &p, [0., 0., -1.], 4.)
        .unwrap_err()
        .to_string();
    assert!(error.contains("boundary"), "{error}");
}
#[test]
fn diagonal_trace_after_cut_uses_canonical_shared_edge_intervals() {
    let mut m = authored();
    for p in m.vertices.values_mut() {
        p[2] = 0.1 * p[0] * p[1];
    }
    let faces = m.faces.keys().copied().collect::<Vec<_>>();
    let loop_path = [
        [-0.63, -0.41, 1.],
        [0.57, -0.41, 1.],
        [0.57, 0.49, 1.],
        [-0.63, 0.49, 1.],
    ];
    let cut = surface_path::cut(&m, &faces, &loop_path, [0., 0., -1.], 2.).unwrap();
    let trace = surface_path::project_path(
        &cut.mesh,
        &cut.inside,
        &[[-0.2, -0.2, 1.], [0.2, 0.2, 1.]],
        false,
        [0., 0., -1.],
        2.,
    )
    .unwrap();
    assert!(!trace.pieces.is_empty());
    assert_eq!(trace.pieces[0].start_t, 0.);
    assert_eq!(trace.pieces.last().unwrap().end_t, 1.);
    for pair in trace.pieces.windows(2) {
        assert!((pair[0].end_t - pair[1].start_t).abs() < 1e-12);
        for k in 0..3 {
            assert!((pair[0].end[k] - pair[1].start[k]).abs() < 1e-8);
        }
    }
}
#[test]
fn rotated_direction_trace_after_cut_remains_fully_covered() {
    let mut m = authored();
    for p in m.vertices.values_mut() {
        p[2] = 0.1 * p[0] * p[1];
    }
    let faces = m.faces.keys().copied().collect::<Vec<_>>();
    let loop_path = [
        [-0.63, -0.41, 1.],
        [0.57, -0.41, 1.],
        [0.57, 0.49, 1.],
        [-0.63, 0.49, 1.],
    ];
    let mut cut = surface_path::cut(&m, &faces, &loop_path, [0., 0., -1.], 2.).unwrap();
    let (s, c) = 0.37f64.sin_cos();
    let rotate = |p: [f32; 3]| {
        [
            (c * f64::from(p[0]) + s * f64::from(p[2])) as f32,
            p[1],
            (-s * f64::from(p[0]) + c * f64::from(p[2])) as f32,
        ]
    };
    for p in cut.mesh.vertices.values_mut() {
        *p = rotate(*p);
    }
    let path = [rotate([-0.2, -0.2, 1.]), rotate([0.2, 0.2, 1.])];
    let trace = surface_path::project_path(
        &cut.mesh,
        &cut.inside,
        &path,
        false,
        rotate([0., 0., -1.]),
        2.,
    )
    .unwrap();
    assert_eq!(trace.pieces[0].start_t, 0.);
    assert_eq!(trace.pieces.last().unwrap().end_t, 1.);
    for pair in trace.pieces.windows(2) {
        assert!((pair[0].end_t - pair[1].start_t).abs() < 1e-8);
        for k in 0..3 {
            assert!((pair[0].end[k] - pair[1].start[k]).abs() < 1e-8);
        }
    }
}
#[test]
fn shared_edge_trace_fix_does_not_accept_folded_layers() {
    let mut m = grid([2, 1]);
    for p in m.vertices.values_mut() {
        if p[0] < 0. {
            p[2] = -p[0];
            p[0] = -p[0];
        }
    }
    for f in m.faces.values_mut() {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    }
    validate(&m).unwrap();
    let faces = m.faces.keys().copied().collect::<Vec<_>>();
    let error = surface_path::project_path(
        &m,
        &faces,
        &[[0.2, -0.2, 2.], [0.8, 0.2, 2.]],
        false,
        [0., 0., -1.],
        3.,
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("folds"), "{error}");
}

mod detail_stamping_tests {
    use mesh_model::{
        Operation, PolyMesh, Primitive, VertexId,
        game::{
            DetailPlacementMode, DetailStampKind, FaceBarycentricAnchor, SurfaceDetailSpec,
            stamp_surface_details,
        },
        plan_and_evaluate, validate,
    };

    fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
        a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
    }

    fn len3(a: [f32; 3]) -> f32 {
        dot3(a, a).sqrt()
    }

    fn assert_orthonormal_frame(t: [f32; 3], b: [f32; 3], n: [f32; 3]) {
        assert!((len3(t) - 1.0).abs() < 1e-4, "non-unit tangent: {t:?}");
        assert!((len3(b) - 1.0).abs() < 1e-4, "non-unit bitangent: {b:?}");
        assert!((len3(n) - 1.0).abs() < 1e-4, "non-unit normal: {n:?}");
        assert!(
            dot3(t, b).abs() < 1e-4,
            "tangent not orthogonal to bitangent"
        );
        assert!(dot3(t, n).abs() < 1e-4, "tangent not orthogonal to normal");
        assert!(
            dot3(b, n).abs() < 1e-4,
            "bitangent not orthogonal to normal"
        );
        let cross = [
            t[1] * b[2] - t[2] * b[1],
            t[2] * b[0] - t[0] * b[2],
            t[0] * b[1] - t[1] * b[0],
        ];
        assert!(
            dot3(cross, n) > 0.999,
            "expected right-handed (T, B, N) frame, got det={}",
            dot3(cross, n)
        );
    }

    #[test]
    fn stamps_rivets_and_straps_on_curved_cylinder_align_to_radial_normals() {
        let (_, cyl) = plan_and_evaluate(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Cylinder {
                radius: 1.0,
                height: 2.0,
                segments: 24,
            }),
        )
        .expect("cylinder");

        let ring_points: Vec<[f32; 3]> = (0..8)
            .map(|i| {
                let ang = std::f32::consts::TAU * (i as f32) / 8.0;
                [ang.cos() * 1.05, ang.sin() * 1.05, 0.0]
            })
            .collect();

        let mut rivet_spec = SurfaceDetailSpec::new(
            DetailStampKind::Rivet,
            DetailPlacementMode::WorldPoints {
                points: ring_points,
                tangent_hint: Some([0.0, 0.0, 1.0]),
            },
        );
        rivet_spec.scale = 0.09;
        rivet_spec.height = 0.035;
        rivet_spec.selection_name = "barrel_rivets".into();

        let (stamped_a, report_a) = stamp_surface_details(&cyl, &rivet_spec).expect("stamp rivets");
        let (stamped_b, report_b) =
            stamp_surface_details(&cyl, &rivet_spec).expect("stamp rivets repeat");

        assert_eq!(stamped_a, stamped_b);
        assert_eq!(report_a, report_b);

        validate(&stamped_a).expect("validated riveted cylinder");
        assert_eq!(report_a.placed_count, 8);
        assert_eq!(report_a.selection_name, "barrel_rivets");
        assert_eq!(report_a.material_slot, 1);
        assert!(!report_a.stamped_faces.is_empty());

        for (&fid, orig_face) in &cyl.faces {
            let kept = &stamped_a.faces[&fid];
            assert_eq!(kept.material, orig_face.material);
            assert_eq!(kept.corner_uvs, orig_face.corner_uvs);
        }
        for &fid in &report_a.stamped_faces {
            assert_eq!(stamped_a.faces[&fid].material, report_a.material_slot);
        }

        for frame in &report_a.frames {
            assert_orthonormal_frame(frame.tangent, frame.bitangent, frame.normal);
            let radial_len = frame.position[0].hypot(frame.position[1]).max(1e-6);
            let expected_n = [
                frame.position[0] / radial_len,
                frame.position[1] / radial_len,
                0.0,
            ];
            let align = dot3(frame.normal, expected_n);
            assert!(
                align > 0.96,
                "cylinder normal alignment too low ({align:.4}) at {:?}",
                frame.position
            );
        }

        let mut strap_spec = SurfaceDetailSpec::new(
            DetailStampKind::Strap,
            DetailPlacementMode::GeodesicStrip {
                start_point: [1.0, 0.0, -0.5],
                end_point: [0.0, 1.0, 0.5],
                count: 6,
                align_tangent_to_path: true,
            },
        );
        strap_spec.scale = 0.08;
        strap_spec.height = 0.025;
        let (with_strap, strap_rep) =
            stamp_surface_details(&stamped_a, &strap_spec).expect("stamp strap");
        validate(&with_strap).expect("validated cylinder with rivets + strap");
        assert_eq!(strap_rep.placed_count, 6);
        assert_eq!(strap_rep.material_slot, 2);
    }

    #[test]
    fn stamps_all_eight_detail_kinds_on_curved_sphere_and_torus() {
        let (_, sphere) = plan_and_evaluate(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Sphere {
                radius: 1.2,
                segments: 20,
                rings: 12,
            }),
        )
        .expect("sphere");

        let (_, torus) = plan_and_evaluate(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Torus {
                major_radius: 1.5,
                minor_radius: 0.45,
                segments: 20,
                minor_segments: 12,
            }),
        )
        .expect("torus");

        let mut equator_verts: Vec<(f32, VertexId)> = sphere
            .vertices
            .iter()
            .filter(|(_, p)| p[2].abs() < 0.22 && p[0].hypot(p[1]) > 0.9)
            .map(|(&vid, p)| (p[1].atan2(p[0]), vid))
            .collect();
        equator_verts.sort_by(|a, b| a.0.total_cmp(&b.0));
        let loop_vids: Vec<VertexId> = equator_verts.into_iter().map(|(_, vid)| vid).collect();
        assert!(
            loop_vids.len() >= 8,
            "expected sphere equator loop vertices"
        );

        let all_kinds = [
            DetailStampKind::Rivet,
            DetailStampKind::HexBolt,
            DetailStampKind::RunePlate,
            DetailStampKind::BevelTrim,
            DetailStampKind::Buckle,
            DetailStampKind::Strap,
            DetailStampKind::PanelSeam,
            DetailStampKind::Molding,
        ];

        let first_face = *sphere.faces.keys().next().expect("sphere face");
        for (idx, kind) in all_kinds.iter().enumerate() {
            let placement = match idx % 4 {
                0 => DetailPlacementMode::FaceBarycentric {
                    anchors: vec![FaceBarycentricAnchor {
                        face_id: first_face,
                        barycentric: [0.33, 0.33, 0.34],
                        tangent_angle_deg: 25.0,
                    }],
                },
                1 => DetailPlacementMode::WorldPoints {
                    points: vec![[1.2, 0.0, 0.2], [-1.2, 0.0, 0.2]],
                    tangent_hint: None,
                },
                2 => DetailPlacementMode::EdgeLoop {
                    vertices: loop_vids.clone(),
                    count: 6,
                    closed: true,
                    align_tangent_to_path: true,
                },
                _ => DetailPlacementMode::GeodesicStrip {
                    start_point: [0.9, 0.6, 0.4],
                    end_point: [-0.9, 0.6, 0.4],
                    count: 4,
                    align_tangent_to_path: true,
                },
            };
            let mut spec = SurfaceDetailSpec::new(*kind, placement);
            spec.scale = 0.07;
            spec.height = 0.025;
            let (out, rep) = stamp_surface_details(&sphere, &spec)
                .unwrap_or_else(|e| panic!("stamp {kind:?} on sphere failed: {e}"));
            validate(&out).unwrap_or_else(|e| panic!("validate {kind:?} failed: {e}"));
            assert!(out.faces.len() > sphere.faces.len());
            assert_eq!(rep.kind, *kind);
            for frame in &rep.frames {
                assert_orthonormal_frame(frame.tangent, frame.bitangent, frame.normal);
                let r_len = len3(frame.position).max(1e-6);
                let radial = [
                    frame.position[0] / r_len,
                    frame.position[1] / r_len,
                    frame.position[2] / r_len,
                ];
                assert!(
                    dot3(frame.normal, radial) > 0.90,
                    "sphere normal mismatch for {kind:?}: dot={:.4}",
                    dot3(frame.normal, radial)
                );
            }
        }

        let torus_pts: Vec<[f32; 3]> = (0..6)
            .map(|i| {
                let a = std::f32::consts::TAU * (i as f32) / 6.0;
                [a.cos() * 2.0, a.sin() * 2.0, 0.0]
            })
            .collect();
        let mut bolt_spec = SurfaceDetailSpec::new(
            DetailStampKind::HexBolt,
            DetailPlacementMode::WorldPoints {
                points: torus_pts,
                tangent_hint: Some([0.0, 0.0, 1.0]),
            },
        );
        bolt_spec.scale = 0.10;
        bolt_spec.height = 0.04;
        let (torus_out, torus_rep) =
            stamp_surface_details(&torus, &bolt_spec).expect("torus bolts");
        validate(&torus_out).expect("validated torus with bolts");
        assert_eq!(torus_rep.placed_count, 6);
        for frame in &torus_rep.frames {
            assert_orthonormal_frame(frame.tangent, frame.bitangent, frame.normal);
        }
    }
}
