use mesh_model::{
    conform::{self, AmbiguityPolicy, NormalPolicy, Projection},
    *,
};

fn projected(
    target: &PolyMesh,
    point: [f32; 3],
    policy: NormalPolicy,
    ambiguity: AmbiguityPolicy,
) -> conform::ProjectionSample {
    conform::inspect_projection(
        target,
        &[point],
        &Projection::Nearest,
        1000.,
        policy,
        ambiguity,
    )
    .unwrap()
    .samples
    .remove(0)
    .unwrap()
}
fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2])
}
fn mounted_cap(u0: f64) -> (PolyMesh, [f64; 3]) {
    let end = [2., 0., (u0 + 2.).cosh() - u0.cosh()];
    let length = (u0 + 2.).sinh() - u0.sinh();
    let path = catenary::path([0.; 3], end, [0., 0., -1.], length, 48, 0.00015).unwrap();
    let profile = Profile {
        outer: ProfileShape::Circle {
            center: [0.; 2],
            radius: 0.025,
            segments: 12,
        },
        holes: vec![],
    };
    let planned = plan(
        &PolyMesh::default(),
        &Operation::OpenPathSweep {
            profile,
            path: path.points.iter().map(|p| p.map(|v| v as f32)).collect(),
            initial_up: [0., 1., 0.],
            twist_degrees: 0.,
            station_tangents: None,
            start_tangent: None,
            end_tangent: None,
            material: 1,
        },
    )
    .unwrap();
    let source = evaluate_reference(&planned).unwrap();
    let smooth = evaluate_reference(
        &plan(
            &source,
            &Operation::SetFaceShading {
                faces: planned.output_roles["outer_walls"].clone(),
                shading: FaceShading::Smooth,
            },
        )
        .unwrap(),
    )
    .unwrap();
    let target = game::extract(
        &smooth,
        &planned.output_roles["end_cap"],
        game::RegionCap::Open,
    )
    .unwrap();
    assert!(
        target
            .faces
            .values()
            .all(|face| face.shading == FaceShading::Flat)
    );
    let dx = 2. / 48.;
    let slope = ((u0 + 2.).cosh() - (u0 + 2. - dx).cosh()) / dx;
    let scale = 1_f64.hypot(slope);
    (target, [1. / scale, 0., slope / scale])
}
#[test]
fn logical_face_fits_the_frozen_mounted_cap_without_changing_triangle_contacts() {
    for u0 in [-1., -0.5] {
        let (target, expected) = mounted_cap(u0);
        let before = target.clone();
        let point = [2., 0., 2.];
        let sample = |policy| {
            conform::inspect_projection(
                &target,
                &[point],
                &Projection::Directional {
                    direction: [0., 0., -1.],
                },
                3.,
                policy,
                AmbiguityPolicy::Canonical,
            )
            .unwrap()
            .samples
            .remove(0)
            .unwrap()
        };
        let triangle = sample(NormalPolicy::HitTriangle);
        let smooth = sample(NormalPolicy::InterpolatedSmooth);
        let logical = sample(NormalPolicy::LogicalFace);
        assert!(distance(triangle.normal, expected) > 3e-6);
        assert!(distance(logical.normal, expected) < 3e-6);
        for other in [&smooth, &logical] {
            assert_eq!(other.face, triangle.face);
            assert_eq!(other.triangle, triangle.triangle);
            assert_eq!(other.point, triangle.point);
            assert_eq!(other.barycentric, triangle.barycentric);
            assert_eq!(other.normal_face, triangle.normal_face);
            assert_eq!(other.normal_triangle, triangle.normal_triangle);
            assert_eq!(other.feature_vertices, triangle.feature_vertices);
            assert_eq!(other.feature_candidates, triangle.feature_candidates);
        }
        assert_eq!(sample(NormalPolicy::HitTriangle), triangle);
        assert_eq!(sample(NormalPolicy::InterpolatedSmooth), smooth);
        assert_eq!(target, before);
        let mut rotated = target.clone();
        let face = rotated.faces.values_mut().next().unwrap();
        face.vertices.rotate_left(3);
        face.corner_uvs.rotate_left(3);
        let cyclic = conform::inspect_projection(
            &rotated,
            &[point],
            &Projection::Directional {
                direction: [0., 0., -1.],
            },
            3.,
            NormalPolicy::LogicalFace,
            AmbiguityPolicy::Canonical,
        )
        .unwrap()
        .samples
        .remove(0)
        .unwrap();
        assert!(distance(logical.normal, cyclic.normal) < 1e-14);
    }
}
fn holed_plane() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Profile {
                profile: Profile {
                    outer: ProfileShape::Rectangle {
                        center: [0.; 2],
                        size: [8192., 6144.],
                    },
                    holes: vec![
                        ProfileHole {
                            name: "left".into(),
                            shape: ProfileShape::Rectangle {
                                center: [-2048., 0.],
                                size: [1024., 1024.],
                            },
                        },
                        ProfileHole {
                            name: "right".into(),
                            shape: ProfileShape::Rectangle {
                                center: [2048., 0.],
                                size: [1024., 1024.],
                            },
                        },
                    ],
                },
            }),
        )
        .unwrap(),
    )
    .unwrap()
}
#[test]
fn logical_area_is_stable_with_oriented_holes_cyclic_starts_and_large_translation() {
    let source = holed_plane();
    let base = 1073741824_f32;
    let mesh = evaluate_reference(
        &plan(
            &source,
            &Operation::Transform {
                vertices: source.vertices.keys().copied().collect(),
                matrix: [[1., 0., 0.], [0., 1., 0.], [1., 1., 1.]],
                offset: [base; 3],
            },
        )
        .unwrap(),
    )
    .unwrap();
    let point = [base + 3072., base + 2048., base + 5120.];
    let first = projected(
        &mesh,
        point,
        NormalPolicy::LogicalFace,
        AmbiguityPolicy::Reject,
    );
    let expected = [-1., -1., 1.].map(|v| v / 3_f64.sqrt());
    assert!(distance(first.normal, expected) < 1e-14);
    let mut rotated = mesh.clone();
    let face = rotated.faces.values_mut().next().unwrap();
    for range in face.ring_ranges().unwrap() {
        face.vertices[range.clone()].rotate_left(1);
        face.corner_uvs[range].rotate_left(1);
    }
    // Swap the stored hole slots together with their semantic names and UV corners.
    face.hole_names.swap(0, 1);
    for index in 0..4 {
        face.vertices.swap(4 + index, 8 + index);
        face.corner_uvs.swap(4 + index, 8 + index);
    }
    let second = projected(
        &rotated,
        point,
        NormalPolicy::LogicalFace,
        AmbiguityPolicy::Reject,
    );
    assert!(distance(first.normal, second.normal) < 1e-14);
    assert!(!second.ambiguous);
}
#[test]
fn shared_edges_compare_competing_logical_faces_and_keep_canonical_witnesses() {
    let source = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap();
    let point = [1., 0., 1.];
    assert!(
        conform::inspect_projection(
            &source,
            &[point],
            &Projection::Nearest,
            1.,
            NormalPolicy::LogicalFace,
            AmbiguityPolicy::Reject
        )
        .is_err()
    );
    let logical = projected(
        &source,
        point,
        NormalPolicy::LogicalFace,
        AmbiguityPolicy::Canonical,
    );
    let triangle = projected(
        &source,
        point,
        NormalPolicy::HitTriangle,
        AmbiguityPolicy::Canonical,
    );
    assert!(logical.ambiguous && logical.normal_disagreement > 1.);
    assert_eq!(logical.normal_face, triangle.normal_face);
    assert_eq!(logical.normal_triangle, triangle.normal_triangle);
    assert_eq!(logical.face, triangle.face);
    assert_eq!(logical.triangle, triangle.triangle);
    assert_eq!(logical.point, triangle.point);
    assert_eq!(logical.barycentric, triangle.barycentric);
    assert_eq!(logical.feature_vertices, triangle.feature_vertices);
    assert_eq!(logical.feature_candidates, triangle.feature_candidates);
    assert_eq!(logical.normal, triangle.normal);
    assert_eq!(
        serde_json::to_value(NormalPolicy::HitTriangle).unwrap(),
        "hit_triangle"
    );
    assert_eq!(
        serde_json::to_value(NormalPolicy::InterpolatedSmooth).unwrap(),
        "interpolated_smooth"
    );
    assert_eq!(
        serde_json::to_value(NormalPolicy::LogicalFace).unwrap(),
        "logical_face"
    );
    assert_eq!(NormalPolicy::default(), NormalPolicy::InterpolatedSmooth);
}
