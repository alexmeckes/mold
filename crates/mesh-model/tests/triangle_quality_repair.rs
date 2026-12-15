use mesh_model::{game::derived::*, *};

fn patch() -> PolyMesh {
    let mut m = PolyMesh::default();
    let p = [[-2., 0., 0.], [2., 0., 0.], [0., 0.25, 0.], [0., -1., 0.]];
    for (i, p) in p.into_iter().enumerate() {
        m.vertices.insert(VertexId(i as u64 + 1), p);
    }
    for (i, ring) in [[1, 2, 3], [2, 1, 4]].into_iter().enumerate() {
        let id = FaceId(i as u64 + 5);
        let vertices: Vec<_> = ring.into_iter().map(VertexId).collect();
        let uv: Vec<_> = vertices
            .iter()
            .map(|v| {
                let p = m.vertices[v];
                [p[0], p[1]]
            })
            .collect();
        m.game_attributes.uv1.insert(id, uv.clone());
        m.game_attributes.colors.insert(
            id,
            uv.iter()
                .map(|p| [p[0] / 8. + 0.5, p[1] / 8. + 0.5, 0.5, 1.])
                .collect(),
        );
        m.faces.insert(
            id,
            PolyFace {
                vertices,
                corner_uvs: uv,
                material: 0,
                quad_diagonal: None,
                shading: Default::default(),
                hole_starts: vec![],
                hole_names: vec![],
            },
        );
    }
    for (i, ring) in [[1, 2], [2, 3], [3, 1], [1, 4], [4, 2]]
        .into_iter()
        .enumerate()
    {
        m.edges.insert(
            EdgeId(i as u64 + 7),
            PolyEdge {
                vertices: ring.map(VertexId),
                seam: false,
                crease: 0.,
            },
        );
    }
    m.next_id = 12;
    m
}
fn options() -> TriangleQualityRepairOptions {
    TriangleQualityRepairOptions {
        limits: LodQualityLimits {
            minimum_triangle_angle_degrees: Some(10.),
            ..Default::default()
        },
        ..Default::default()
    }
}
#[test]
fn flips_planar_affine_patch_without_reduction_or_sample_changes() {
    let m = patch();
    let before = m.clone();
    let r = repair_triangle_quality(&m, &options()).unwrap();
    assert!(r.success, "{:?}", r.rejections);
    assert!(r.changed);
    assert_eq!(r.flips, 1);
    assert_eq!(r.mesh.vertices, m.vertices);
    for (id, p) in &m.vertices {
        assert_eq!(r.mesh.vertices[id].map(f32::to_bits), p.map(f32::to_bits));
    }
    assert_eq!(r.mesh.faces.len(), 2);
    assert_eq!(r.mesh.edges.len(), 5);
    assert_eq!(r.final_quality.represented_triangles, 2);
    assert!(r.protected_attributes.passed);
    assert!(
        r.final_quality
            .triangle_minimum_angle_degrees
            .as_ref()
            .unwrap()
            .min
            > r.initial_quality
                .triangle_minimum_angle_degrees
                .as_ref()
                .unwrap()
                .min
    );
    for (id, f) in &r.mesh.faces {
        for (i, v) in f.vertices.iter().enumerate() {
            let p = m.vertices[v];
            assert_eq!(f.corner_uvs[i], [p[0], p[1]]);
            assert_eq!(r.mesh.game_attributes.uv1[id][i], [p[0], p[1]]);
            assert_eq!(
                r.mesh.game_attributes.colors[id][i],
                [p[0] / 8. + 0.5, p[1] / 8. + 0.5, 0.5, 1.]
            );
        }
    }
    assert_eq!(m, before);
    assert_eq!(r, repair_triangle_quality(&m, &options()).unwrap());
}
#[test]
fn passing_source_preserves_every_authored_field() {
    let m = patch();
    let o = TriangleQualityRepairOptions {
        limits: LodQualityLimits {
            minimum_triangle_shape: Some(0.),
            ..Default::default()
        },
        ..Default::default()
    };
    let r = repair_triangle_quality(&m, &o).unwrap();
    assert!(r.success);
    assert!(!r.changed);
    assert_eq!(r.mesh, m);
    assert_eq!((r.flips, r.attempts, r.quality_evaluations), (0, 0, 0));
    assert_eq!(r.initial_quality, r.final_quality);
}
#[test]
fn warped_and_non_affine_attributes_do_not_flip() {
    let mut m = patch();
    m.vertices.get_mut(&VertexId(4)).unwrap()[2] = 0.125;
    let r = repair_triangle_quality(&m, &options()).unwrap();
    assert!(!r.changed);
    assert!(r.rejections.non_planar > 0);
    for channel in 0..3 {
        let mut m = patch();
        match channel {
            0 => m.faces.get_mut(&FaceId(6)).unwrap().corner_uvs[2][0] += 0.125,
            1 => m.game_attributes.uv1.get_mut(&FaceId(6)).unwrap()[2][0] += 0.125,
            _ => m.game_attributes.colors.get_mut(&FaceId(6)).unwrap()[2][0] += 0.125,
        };
        let r = repair_triangle_quality(&m, &options()).unwrap();
        assert_eq!(r.mesh, m);
        assert!(r.rejections.non_affine_attributes > 0);
    }
}
#[test]
fn seam_and_crease_protections_remain_primitive_guards() {
    for crease in [false, true] {
        let mut m = patch();
        let e = m.edges.get_mut(&EdgeId(7)).unwrap();
        if crease {
            e.crease = 1.;
        } else {
            e.seam = true;
        }
        let r = repair_triangle_quality(&m, &options()).unwrap();
        assert_eq!(r.mesh, m);
        assert!(r.rejections.operation_guard > 0);
    }
}
#[test]
fn explicit_work_caps_and_invalid_options() {
    let m = patch();
    let mut o = options();
    o.max_flips = 0;
    let r = repair_triangle_quality(&m, &o).unwrap();
    assert_eq!(r.termination, TriangleQualityRepairTermination::FlipBudget);
    assert_eq!(r.attempts, 0);
    o.max_flips = 32;
    o.max_attempts = 0;
    let r = repair_triangle_quality(&m, &o).unwrap();
    assert_eq!(
        r.termination,
        TriangleQualityRepairTermination::AttemptBudget
    );
    o.max_attempts = 1;
    assert!(repair_triangle_quality(&m, &o).unwrap().attempts <= 1);
    o.max_attempts = 4097;
    assert!(repair_triangle_quality(&m, &o).is_err());
    o.max_attempts = 1;
    o.max_flips = 257;
    assert!(repair_triangle_quality(&m, &o).is_err());
}
#[test]
fn optional_channel_presence_must_match_across_patch() {
    let mut m = patch();
    m.game_attributes.uv1.remove(&FaceId(6));
    let r = repair_triangle_quality(&m, &options()).unwrap();
    assert_eq!(r.mesh, m);
    assert!(r.rejections.non_affine_attributes > 0);
}
fn two_patches() -> PolyMesh {
    let mut m = patch();
    let other = patch();
    for (id, mut p) in other.vertices {
        p[0] += 8.;
        m.vertices.insert(VertexId(id.0 + 20), p);
    }
    for (id, mut f) in other.faces {
        for v in &mut f.vertices {
            v.0 += 20;
        }
        m.faces.insert(FaceId(id.0 + 20), f);
    }
    for (id, mut e) in other.edges {
        for v in &mut e.vertices {
            v.0 += 20;
        }
        m.edges.insert(EdgeId(id.0 + 20), e);
    }
    for (id, v) in other.game_attributes.uv1 {
        m.game_attributes.uv1.insert(FaceId(id.0 + 20), v);
    }
    for (id, v) in other.game_attributes.colors {
        m.game_attributes.colors.insert(FaceId(id.0 + 20), v);
    }
    m.next_id = 32;
    m
}
#[test]
fn disjoint_parts_allow_global_plateau_and_obey_evaluation_cap() {
    let m = two_patches();
    let mut o = options();
    o.limits.max_evaluations = 1;
    let r = repair_triangle_quality(&m, &o).unwrap();
    assert!(r.changed);
    assert!(!r.success);
    assert_eq!(r.flips, 1);
    assert_eq!(r.quality_evaluations, 1);
    assert_eq!(
        r.termination,
        TriangleQualityRepairTermination::QualityEvaluationBudget
    );
    assert_eq!(
        r.initial_quality.triangle_shape.as_ref().unwrap().min,
        r.final_quality.triangle_shape.as_ref().unwrap().min
    );
    assert_eq!(r.mesh.vertices, m.vertices);
    assert_eq!(r.mesh.faces.len(), m.faces.len());
    let r = repair_triangle_quality(&m, &options()).unwrap();
    assert!(r.success);
    assert_eq!(r.flips, 2);
}
#[test]
fn shared_corner_bit_patterns_are_protected() {
    let mut m = patch();
    m.faces.get_mut(&FaceId(6)).unwrap().corner_uvs[0][1] = -0.;
    let r = repair_triangle_quality(&m, &options()).unwrap();
    assert_eq!(r.mesh, m);
    assert!(r.rejections.non_affine_attributes > 0);
}
