use mesh_model::*;
use std::collections::{BTreeMap, BTreeSet};
#[path = "support/surface_fixture.rs"]
mod support;

fn rectangle(folded: bool) -> surface_offset_band::Params {
    // Signed intrinsic hinge distance, y. The right triangle has world edge
    // length sqrt(2), so barycentric x differs from physical x.
    let anchors = [(-0.2f32, 0.2f32), (0.3, 0.2), (0.3, 0.5), (-0.2, 0.5)];
    let anchor = |(x, y): (f32, f32)| {
        if x < 0. {
            (FaceId(5), [-x, 1. + x - y, y])
        } else {
            let x = if folded { x / 2f32.sqrt() } else { x };
            (FaceId(6), [1. - x - y, x, y])
        }
    };
    surface_offset_band::Params {
        curve: surface_trace::Params {
            spans: (0..4)
                .map(|i| {
                    let (a, wa) = anchor(anchors[i]);
                    let (b, wb) = anchor(anchors[(i + 1) % 4]);
                    surface_trace::Span {
                        route: if a == b { vec![a] } else { vec![a, b] },
                        start: wa,
                        end: wb,
                    }
                })
                .collect(),
            closed: true,
            mark_seam: false,
        },
        distances: vec![-0.04, 0.04],
        miter_limit: 2.,
        mark_seam: true,
    }
}
fn flat() -> PolyMesh {
    let mut mesh = support::fixture(false);
    mesh.vertices.get_mut(&VertexId(4)).unwrap()[2] = 0.;
    // Re-author affine channels after flattening.
    for (&id, f) in &mut mesh.faces {
        let offset = if id == FaceId(5) { 0. } else { 10. };
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| {
                let p = mesh.vertices[v];
                [p[0] + offset, p[1] - offset]
            })
            .collect();
        mesh.game_attributes.uv1.insert(
            id,
            f.corner_uvs
                .iter()
                .map(|p| [p[0] + 2., p[1] + 3.])
                .collect(),
        );
        mesh.game_attributes.colors.insert(
            id,
            f.vertices
                .iter()
                .map(|v| {
                    let p = mesh.vertices[v];
                    [0.5 + p[0] * 0.1, 0.5 + p[1] * 0.1, 0.5 + p[2] * 0.1, 1.]
                })
                .collect(),
        );
    }
    validate(&mesh).unwrap();
    mesh
}
fn face_area(mesh: &PolyMesh, id: FaceId) -> f64 {
    let f = &mesh.faces[&id];
    // The output is planar per source facet; signed ring area also handles holes.
    let normal = if mesh.vertices[&f.vertices[0]][2] == 0.
        && f.vertices.iter().all(|v| mesh.vertices[v][2] == 0.)
    {
        [0., 0., 1.]
    } else {
        [-1. / 2f64.sqrt(), 0., 1. / 2f64.sqrt()]
    };
    f.ring_ranges()
        .unwrap()
        .into_iter()
        .map(|range| {
            let p = f.vertices[range.clone()]
                .iter()
                .map(|v| mesh.vertices[v].map(f64::from))
                .collect::<Vec<_>>();
            (0..p.len())
                .map(|i| {
                    let a = p[i];
                    let b = p[(i + 1) % p.len()];
                    let cross = [
                        a[1] * b[2] - a[2] * b[1],
                        a[2] * b[0] - a[0] * b[2],
                        a[0] * b[1] - a[1] * b[0],
                    ];
                    (0..3).map(|k| cross[k] * normal[k]).sum::<f64>() * 0.5
                })
                .sum::<f64>()
        })
        .sum::<f64>()
        .abs()
}
#[test]
fn analytic_physical_band_width_and_area_on_flat_and_folded_surface() {
    for folded in [false, true] {
        let source = if folded {
            support::fixture(false)
        } else {
            flat()
        };
        let before = source.clone();
        let p = rectangle(folded);
        let plan = surface_offset_band::build(&source, &[FaceId(5), FaceId(6)], &p).unwrap();
        let mesh = evaluate_reference(&plan).unwrap();
        validate(&mesh).unwrap();
        assert_eq!(source, before);
        for (v, p) in &source.vertices {
            assert_eq!(&mesh.vertices[v], p);
        }
        // A rectangle's mitered parallel strip area is 2*d*perimeter.
        let band_area = plan.output_roles["band"]
            .iter()
            .map(|&f| face_area(&mesh, f))
            .sum::<f64>();
        assert!((band_area - 0.128).abs() < 2e-6, "{band_area}");
        let source_area = source
            .faces
            .keys()
            .map(|&f| face_area(&source, f))
            .sum::<f64>();
        let output_area = mesh.faces.keys().map(|&f| face_area(&mesh, f)).sum::<f64>();
        assert!((source_area - output_area).abs() < 2e-6);
        for (i, d) in [-0.04f64, 0.04].into_iter().enumerate() {
            let edges = &plan.edge_roles[&format!("loop_{i}")];
            let mut degrees = BTreeMap::<VertexId, usize>::new();
            for e in edges {
                assert!(mesh.edges[e].seam);
                for v in mesh.edges[e].vertices {
                    *degrees.entry(v).or_default() += 1;
                }
            }
            assert!(degrees.values().all(|&n| n == 2));
            let points = degrees
                .keys()
                .map(|v| {
                    let p = mesh.vertices[v];
                    [
                        f64::from(p[0]) * if folded && p[0] > 0. { 2f64.sqrt() } else { 1. },
                        f64::from(p[1]),
                    ]
                })
                .collect::<Vec<_>>();
            let xmin = points.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
            let xmax = points
                .iter()
                .map(|p| p[0])
                .fold(f64::NEG_INFINITY, f64::max);
            let ymin = points.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
            let ymax = points
                .iter()
                .map(|p| p[1])
                .fold(f64::NEG_INFINITY, f64::max);
            assert!((xmin - (-0.2 + d)).abs() < 3e-7);
            assert!((xmax - (0.3 - d)).abs() < 3e-7);
            assert!((ymin - (0.2 + d)).abs() < 3e-7);
            assert!((ymax - (0.5 - d)).abs() < 3e-7);
            // Every represented edge lies on an independently specified physical parallel.
            for point in points {
                assert!(
                    [
                        (point[0] - (-0.2 + d)).abs(),
                        (point[0] - (0.3 - d)).abs(),
                        (point[1] - (0.2 + d)).abs(),
                        (point[1] - (0.5 - d)).abs()
                    ]
                    .into_iter()
                    .fold(f64::INFINITY, f64::min)
                        < 3e-7
                );
            }
        }
        // Face fields retain their source ownership across the crease and cuts.
        for (&id, f) in &mesh.faces {
            let parent = plan.provenance[&id][0];
            let offset = if parent == FaceId(5) { 0. } else { 10. };
            assert_eq!(f.material, source.faces[&parent].material);
            assert_eq!(f.shading, FaceShading::Smooth);
            for (i, v) in f.vertices.iter().enumerate() {
                let p = mesh.vertices[v];
                assert!((f.corner_uvs[i][0] - (p[0] + offset)).abs() < 4e-6);
                assert!((f.corner_uvs[i][1] - (p[1] - offset)).abs() < 4e-6);
                assert!((mesh.game_attributes.uv1[&id][i][0] - (p[0] + offset + 2.)).abs() < 5e-6);
                assert!((mesh.game_attributes.colors[&id][i][2] - (0.5 + p[2] * 0.1)).abs() < 3e-6);
            }
        }
        assert!(!plan.output_roles["band"].is_empty());
        assert_eq!(plan.output_roles["band"], plan.output_roles["band_0"]);
    }
}
#[test]
fn multiple_signed_bands_include_zero_and_are_disjoint() {
    let source = flat();
    let mut p = rectangle(false);
    p.distances = vec![-0.06, 0., 0.05, 0.1];
    let plan = surface_offset_band::build(&source, &[FaceId(5), FaceId(6)], &p).unwrap();
    let mut used = BTreeSet::new();
    for i in 0..3 {
        for f in &plan.output_roles[&format!("band_{i}")] {
            assert!(used.insert(f));
        }
    }
    assert_eq!(used.len(), plan.output_roles["band"].len());
    for i in 0..4 {
        assert!(!plan.edge_roles[&format!("loop_{i}")].is_empty());
    }
}
#[test]
fn invalid_widths_corridors_miters_and_clearance_fail_without_mutation() {
    let source = flat();
    let before = source.clone();
    let good = rectangle(false);
    let mut cases = vec![];
    let mut p = good.clone();
    p.distances = vec![0.04, -0.04];
    cases.push(p);
    let mut p = good.clone();
    p.distances = vec![0., 0.];
    cases.push(p);
    let mut p = good.clone();
    p.distances = vec![-0.3, 0.3];
    cases.push(p);
    let mut p = good.clone();
    p.distances = vec![-0.04, 0.2];
    cases.push(p);
    let mut p = good.clone();
    p.miter_limit = 1.1;
    cases.push(p);
    let mut p = good.clone();
    p.curve.closed = false;
    cases.push(p);
    let mut p = good.clone();
    p.curve.spans[0].route.reverse();
    cases.push(p);
    let mut p = good.clone();
    p.distances = vec![f32::NAN, 0.];
    cases.push(p);
    for p in cases {
        assert!(surface_offset_band::build(&source, &[FaceId(5), FaceId(6)], &p).is_err());
        assert_eq!(source, before);
    }
}

#[test]
fn intrinsic_curvature_and_unrepresentable_translation_are_rejected() {
    let mesh = obj::import_obj(
        "v 0 0 0.2\nv -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nf 1 2 3\nf 1 3 4\nf 1 4 5\nf 1 5 2\n",
        &obj::ImportOptions::default(),
        1,
    )
    .unwrap()
    .mesh;
    let before = mesh.clone();
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let anchors = [[0.3, 0.3, 0.4], [0.3, 0.4, 0.3], [0.4, 0.3, 0.3]];
    let p = surface_offset_band::Params {
        curve: surface_trace::Params {
            spans: (0..3)
                .map(|i| surface_trace::Span {
                    route: vec![faces[0]],
                    start: anchors[i],
                    end: anchors[(i + 1) % 3],
                })
                .collect(),
            closed: true,
            mark_seam: false,
        },
        distances: vec![-0.04, 0.04],
        miter_limit: 8.,
        mark_seam: false,
    };
    let error = surface_offset_band::build(&mesh, &faces, &p)
        .unwrap_err()
        .to_string();
    assert!(error.contains("intrinsic curvature"), "{error}");
    assert_eq!(mesh, before);
    let mut mesh = flat();
    for p in mesh.vertices.values_mut() {
        p[0] += 100000.;
    }
    let before = mesh.clone();
    assert!(surface_offset_band::build(&mesh, &[FaceId(5), FaceId(6)], &rectangle(false)).is_err());
    assert_eq!(mesh, before);
}
#[test]
fn guide_direct_json_example_executes_on_its_documented_fixture() {
    let guide = include_str!("../../../docs/surface-offset-band.md");
    let line = guide
        .lines()
        .find(|line| line.starts_with("{\"kind\":\"surface_offset_band\""))
        .unwrap();
    let operation: Operation = serde_json::from_str(line).unwrap();
    let plan = plan(&flat(), &operation).unwrap();
    validate(&evaluate_reference(&plan).unwrap()).unwrap();
    assert!(!plan.output_roles["band"].is_empty());
}
