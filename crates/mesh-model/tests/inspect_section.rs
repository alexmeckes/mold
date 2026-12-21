use mesh_model::{
    plane_trim::{Plane, inspect_section},
    *,
};
use num_rational::BigRational as R;
use num_traits::ToPrimitive;
use std::collections::BTreeSet;
fn housing() -> PolyMesh {
    serde_json::from_str(include_str!(
        "fixtures/plane-trim-attributed-housing.mesh.json"
    ))
    .unwrap()
}
fn oblique() -> Plane {
    Plane {
        origin: [0., 0., 1.],
        normal: [-0.125, -0.0625, 1.],
    }
}
fn faces(source: &PolyMesh) -> Vec<FaceId> {
    source.faces.keys().copied().collect()
}
fn area(points: &[[f64; 2]]) -> f64 {
    (0..points.len())
        .map(|i| {
            let a = points[i];
            let b = points[(i + 1) % points.len()];
            a[0] * b[1] - a[1] * b[0]
        })
        .sum::<f64>()
        * 0.5
}
fn read(source: &PolyMesh, target: &[FaceId], plane: &Plane) -> precise::cutting::SectionReport {
    let before = serde_json::to_vec(source).unwrap();
    let report = inspect_section(source, target, plane).unwrap();
    assert_eq!(before, serde_json::to_vec(source).unwrap());
    report
}
fn reject(source: &PolyMesh, target: &[FaceId], plane: &Plane) {
    let before = serde_json::to_vec(source).unwrap();
    assert!(inspect_section(source, target, plane).is_err());
    assert_eq!(before, serde_json::to_vec(source).unwrap());
}
#[test]
fn ordinary_section_retains_annulus_frame_ancestry_and_all_source_bits() {
    let mut source = housing();
    for p in source.vertices.values_mut() {
        if p[2] == 0. {
            p[2] = -0.;
        }
    }
    for e in source.edges.values_mut() {
        e.vertices.reverse();
        e.seam = true;
        e.crease = -0.;
    }
    for face in source.faces.values_mut() {
        face.corner_uvs[0][0] = -0.;
    }
    let plane = oblique();
    let ids = faces(&source);
    let report = read(&source, &ids, &plane);
    assert_eq!(report.regions.len(), 1);
    let region = &report.regions[0];
    assert_eq!(region.outer.len(), 5); // Exact collinear source support stations removed.
    assert_eq!(region.holes.len(), 1);
    assert_eq!(region.holes[0].len(), 4);
    let normal_length = (1f64 + 0.125f64.powi(2) + 0.0625f64.powi(2)).sqrt();
    for k in 0..3 {
        assert!((report.frame.normal[k] - plane.normal[k] / normal_length).abs() < 1e-14);
    }
    let expected = (59f64 / 8.) * normal_length;
    let actual = area(&region.profile.outer).abs() - area(&region.profile.holes[0].points).abs();
    assert!((actual - expected).abs() < 1e-12);
    for (world, chart) in std::iter::once((&region.outer, &region.profile.outer)).chain(
        region
            .holes
            .iter()
            .zip(region.profile.holes.iter().map(|h| &h.points)),
    ) {
        for (p, q) in world.iter().zip(chart) {
            assert!((p[2] - 1. - 0.125 * p[0] - 0.0625 * p[1]).abs() < 1e-14);
            for (k, &coord) in p.iter().enumerate() {
                let reconstructed =
                    report.frame.origin[k] + report.frame.x[k] * q[0] + report.frame.y[k] * q[1];
                assert!((coord - reconstructed).abs() < 2e-12);
            }
        }
    }
    let parents = source
        .faces
        .iter()
        .filter_map(|(&id, f)| {
            let d = f
                .vertices
                .iter()
                .map(|v| {
                    let p = source.vertices[v].map(f64::from);
                    p[2] - 1. - p[0] / 8. - p[1] / 16.
                })
                .collect::<Vec<_>>();
            (d.iter().any(|x| *x < 0.) && d.iter().any(|x| *x > 0.)).then_some(id)
        })
        .collect::<Vec<_>>();
    assert_eq!(parents.len(), 17);
    assert_eq!(region.source_faces, parents);
    let reversed = ids.into_iter().rev().collect::<Vec<_>>();
    assert_eq!(report, read(&source, &reversed, &plane));
}
// Independent fixture append: reserve one disjoint identity range and copy every
// authored record directly. This is not the geometry implementation under test.
fn append_shifted(source: &PolyMesh) -> (PolyMesh, BTreeSet<FaceId>) {
    let mut both = source.clone();
    let shift = source.next_id;
    for (&id, p) in &source.vertices {
        both.vertices
            .insert(VertexId(id.0 + shift), [p[0] + 8., p[1], p[2]]);
    }
    let mut added = BTreeSet::new();
    for (&id, f) in &source.faces {
        let id = FaceId(id.0 + shift);
        let mut f = f.clone();
        for v in &mut f.vertices {
            v.0 += shift;
        }
        both.faces.insert(id, f);
        added.insert(id);
    }
    for (&id, e) in &source.edges {
        let mut e = e.clone();
        for v in &mut e.vertices {
            v.0 += shift;
        }
        both.edges.insert(EdgeId(id.0 + shift), e);
    }
    for (&id, data) in &source.game_attributes.uv1 {
        both.game_attributes
            .uv1
            .insert(FaceId(id.0 + shift), data.clone());
    }
    for (&id, data) in &source.game_attributes.colors {
        both.game_attributes
            .colors
            .insert(FaceId(id.0 + shift), data.clone());
    }
    both.next_id = 2 * source.next_id;
    (both, added)
}
#[test]
fn ordinary_sections_keep_independent_regions_holes_and_frozen_target_domain() {
    let source = housing();
    let (both, added) = append_shifted(&source);
    validate(&both).unwrap();
    let plane = Plane {
        origin: [0., 0., 1.],
        normal: [0., 0., 1.],
    };
    let first = read(&both, &faces(&source), &plane);
    assert_eq!(first.regions.len(), 1);
    assert!(
        first.regions[0]
            .source_faces
            .iter()
            .all(|id| source.faces.contains_key(id))
    );
    let all = read(&both, &faces(&both), &plane);
    assert_eq!(all.frame, first.frame);
    assert_eq!(all.regions.len(), 2);
    let mut seen = BTreeSet::new();
    for region in &all.regions {
        assert_eq!(
            (
                region.outer.len(),
                region.holes.len(),
                region.holes[0].len()
            ),
            (5, 1, 4)
        );
        let a = area(&region.profile.outer).abs() - area(&region.profile.holes[0].points).abs();
        assert!((a - 59. / 8.).abs() < 1e-12);
        let one = region
            .source_faces
            .iter()
            .all(|id| source.faces.contains_key(id));
        let two = region.source_faces.iter().all(|id| added.contains(id));
        assert!(one ^ two);
        assert!(seen.insert(one));
    }
}
fn cube() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap()
}
#[test]
fn ordinary_section_uses_undeclared_warped_quads_actual_physical_diagonal() {
    let mut source = cube();
    for p in source.vertices.values_mut() {
        if p[0] > 0. && p[1] > 0. && p[2] > 0. {
            p[2] += 2f32.powi(-22);
        }
    }
    assert!(source.faces.values().all(|f| f.quad_diagonal.is_none()));
    validate(&source).unwrap();
    let top = source
        .faces
        .values()
        .find(|f| f.vertices.iter().all(|v| source.vertices[v][2] > 0.))
        .unwrap();
    let triangles = face_triangles(&source, top).unwrap();
    let mut shared = triangles[0]
        .iter()
        .copied()
        .filter(|i| triangles[1].contains(i))
        .collect::<Vec<_>>();
    shared.sort();
    assert_eq!(shared, vec![1, 3]); // Precise undeclared fallback would use [0,2].
    let a = source.vertices[&top.vertices[shared[0]]].map(|x| R::from_float(f64::from(x)).unwrap());
    let b = source.vertices[&top.vertices[shared[1]]].map(|x| R::from_float(f64::from(x)).unwrap());
    let target = R::new(1.into(), 4.into());
    let t = (&target - &a[0]) / (&b[0] - &a[0]);
    let expected =
        std::array::from_fn::<_, 3, _>(|k| (&a[k] + &t * (&b[k] - &a[k])).to_f64().unwrap());
    let report = read(
        &source,
        &faces(&source),
        &Plane {
            origin: [0.25, 0., 0.],
            normal: [1., 0., 0.],
        },
    );
    assert_eq!(report.regions.len(), 1);
    assert!(report.regions[0].holes.is_empty());
    assert_eq!(report.regions[0].outer.len(), 5); // Includes the noncollinear diagonal kink.
    assert!(
        report.regions[0]
            .outer
            .iter()
            .any(|p| (0..3).all(|k| (p[k] - expected[k]).abs() < 1e-13))
    );
}
#[test]
fn ordinary_section_rejects_incomplete_nontransverse_invalid_and_overbudget_sources() {
    let source = housing();
    let ids = faces(&source);
    let plane = oblique();
    reject(&source, &[], &plane);
    reject(&source, &ids[..ids.len() - 1], &plane);
    reject(&source, &[ids[0], ids[0]], &plane);
    reject(&source, &[FaceId(source.next_id + 1)], &plane);
    reject(
        &source,
        &ids,
        &Plane {
            origin: [0.; 3],
            normal: [0., 0., 1.],
        },
    ); // Source vertices on plane.
    reject(
        &source,
        &ids,
        &Plane {
            origin: [0., 0., 3.],
            normal: [0., 0., 1.],
        },
    ); // Whole component missed.
    reject(
        &source,
        &ids,
        &Plane {
            origin: [0.; 3],
            normal: [0.; 3],
        },
    );
    reject(
        &source,
        &ids,
        &Plane {
            origin: [f64::NAN, 0., 1.],
            normal: [0., 0., 1.],
        },
    );
    let mut open = source.clone();
    open.faces.remove(&ids[0]);
    open.game_attributes.uv1.remove(&ids[0]);
    open.game_attributes.colors.remove(&ids[0]);
    reject(&open, &faces(&open), &plane);
    let mut too_large = source.clone();
    for i in 0..4097 {
        too_large
            .faces
            .insert(FaceId(source.next_id + i), source.faces[&ids[0]].clone());
    }
    reject(&too_large, &ids, &plane);
}
