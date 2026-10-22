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
