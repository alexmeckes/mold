//! Independent adversarial tests for hole validation and triangulation coverage.
use mesh_model::profile::{Profile, ProfileHole, ProfileShape};
use mesh_model::*;
fn rect(center: [f32; 2], size: [f32; 2]) -> ProfileShape {
    ProfileShape::Rectangle { center, size }
}
fn polygon(points: Vec<[f32; 2]>) -> ProfileShape {
    ProfileShape::Polygon { points }
}
fn model(outer: ProfileShape, holes: Vec<ProfileShape>) -> Result<PolyMesh, ModelError> {
    let profile = Profile {
        outer,
        holes: holes
            .into_iter()
            .enumerate()
            .map(|(i, shape)| ProfileHole {
                name: format!("h{i}"),
                shape,
            })
            .collect(),
    };
    let p = plan(
        &PolyMesh::default(),
        &Operation::Primitive(Primitive::Profile { profile }),
    )?;
    evaluate_reference(&p)
}
#[test]
fn adversarial_profile_boundaries_reject_touch_cross_nest_and_degeneracy() {
    let outer = || rect([0., 0.], [10., 10.]);
    for holes in [
        vec![rect([4., 0.], [2., 2.])], // touches outer edge
        vec![rect([5., 0.], [2., 2.])], // crosses outer edge
        vec![rect([9., 0.], [2., 2.])], // outside
        vec![rect([0., 0.], [4., 4.]), rect([0., 0.], [2., 2.])], // nesting
        vec![rect([-1., 0.], [2., 2.]), rect([1., 0.], [2., 2.])], // shared edge
        vec![rect([-1., -1.], [2., 2.]), rect([1., 1.], [2., 2.])], // shared point
        vec![rect([0., 0.], [2., 2.]), rect([0.5, 0.], [2., 2.])],
    ] {
        assert!(model(outer(), holes).is_err());
    }
    for points in [
        vec![[0., 0.], [2., 2.], [0., 2.], [2., 0.]],
        vec![[0., 0.], [2., 0.], [2., 0.], [0., 2.]],
        vec![[0., 0.], [4., 0.], [2., 0.], [4., 4.], [0., 4.]],
        vec![[0., 0.], [1., 0.], [2., 0.]],
    ] {
        assert!(model(polygon(points), vec![]).is_err());
    }
}
#[test]
fn multiple_holes_have_exact_area_and_no_triangles_cover_voids() {
    for scale in [0.125f32, 1., 1024.] {
        let shift = [13. * scale, -17. * scale];
        let point = |p: [f32; 2]| [shift[0] + p[0] * scale, shift[1] + p[1] * scale];
        let centers = [
            [-3., -2.],
            [0., -2.],
            [3., -2.],
            [-3., 2.],
            [0., 2.],
            [3., 2.],
        ];
        let holes = centers.map(|p| rect(point(p), [scale, scale])).to_vec();
        let m = model(rect(shift, [10. * scale, 8. * scale]), holes).unwrap();
        validate(&m).unwrap();
        let t = triangulate(&m).unwrap();
        let mut area = 0.;
        for tri in &t.mesh.triangles {
            let p = tri.map(|i| t.mesh.positions[i as usize].map(f64::from));
            let cross = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1])
                - (p[1][1] - p[0][1]) * (p[2][0] - p[0][0]);
            assert!(cross > 0.);
            area += cross * 0.5;
        }
        assert_eq!(area, 74. * f64::from(scale).powi(2));
        let index = spatial::SpatialIndex::new(&m).unwrap();
        for center in centers {
            let p = point(center);
            assert!(
                index
                    .ray_cast([p[0] as f64, p[1] as f64, 1.], [0., 0., -1.])
                    .unwrap()
                    .is_none()
            );
        }
        assert!(
            index
                .ray_cast([shift[0] as f64, shift[1] as f64, 1.], [0., 0., -1.])
                .unwrap()
                .is_some()
        );
    }
}
#[test]
fn malformed_hole_metadata_is_rejected_without_panics() {
    let m = model(rect([0., 0.], [10., 10.]), vec![rect([0., 0.], [2., 2.])]).unwrap();
    for starts in [
        vec![0],
        vec![1],
        vec![8],
        vec![u32::MAX],
        vec![4, 3],
        vec![4, 4],
    ] {
        let mut forged = m.clone();
        let f = forged.faces.values_mut().next().unwrap();
        f.hole_names = (0..starts.len()).map(|i| format!("h{i}")).collect();
        f.hole_starts = starts;
        assert!(validate(&forged).is_err());
    }
    for names in [
        vec![],
        vec!["".into()],
        vec!["not valid".into()],
        vec!["x".repeat(65)],
    ] {
        let mut forged = m.clone();
        forged.faces.values_mut().next().unwrap().hole_names = names;
        assert!(validate(&forged).is_err());
    }
}
