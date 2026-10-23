use mesh_model::{
    inset_curved_region::{self, Params, Ring},
    *,
};
fn source(nx: usize, ny: usize) -> PolyMesh {
    let mut text = String::new();
    for y in 0..=ny {
        for x in 0..=nx {
            text.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for y in 0..ny {
        for x in 0..nx {
            let a = y * (nx + 1) + x + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + nx + 2, a + nx + 1));
        }
    }
    let mut mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for f in mesh.faces.values_mut() {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    }
    mesh
}
fn params(width: f32, depth: f32) -> Params {
    Params {
        projection_normal: [0., 0., 1.],
        rings: vec![Ring {
            chart_width: width,
            depth,
        }],
    }
}
#[test]
fn two_quad_collinear_samples_have_independent_width_area_and_depth() {
    let source = source(2, 1);
    let faces = source.faces.keys().copied().collect::<Vec<_>>();
    let plan = inset_curved_region::build(&source, &faces, &params(0.1, -0.05)).unwrap();
    let mesh = evaluate_reference(&plan).unwrap();
    validate(&mesh).unwrap();
    assert_eq!(plan.output_roles["cap"].len(), 2);
    assert_eq!(plan.output_roles["band"].len(), 6);
    for (&id, &p) in &source.vertices {
        assert_eq!(mesh.vertices[&id], p);
    }
    let inner = plan.vertex_roles["inner"]
        .iter()
        .map(|id| mesh.vertices[id])
        .collect::<Vec<_>>();
    for p in &inner {
        assert!((p[2] + 0.05).abs() < 1e-6);
    }
    for (axis, lo, hi) in [(0, 0.1, 1.9), (1, 0.1, 0.9)] {
        assert!((inner.iter().map(|p| p[axis]).fold(f32::INFINITY, f32::min) - lo).abs() < 1e-6);
        assert!(
            (inner
                .iter()
                .map(|p| p[axis])
                .fold(f32::NEG_INFINITY, f32::max)
                - hi)
                .abs()
                < 1e-6
        );
    }
    let mut area = 0.;
    for id in &plan.output_roles["cap"] {
        let f = &mesh.faces[id];
        for i in 0..4 {
            let a = mesh.vertices[&f.vertices[i]];
            let b = mesh.vertices[&f.vertices[(i + 1) % 4]];
            area += (a[0] * b[1] - a[1] * b[0]) * 0.5;
        }
    }
    assert!((area - 1.44).abs() < 1e-6);
}
#[test]
fn warped_source_zero_depth_lifts_to_represented_triangles() {
    let mut source = source(2, 1);
    for p in source.vertices.values_mut() {
        p[2] = 0.2 * p[0] * p[1];
    }
    let faces = source.faces.keys().copied().collect::<Vec<_>>();
    for depth in [0., -0.04] {
        let plan = inset_curved_region::build(&source, &faces, &params(0.1, depth)).unwrap();
        let mesh = evaluate_reference(&plan).unwrap();
        for id in &plan.vertex_roles["inner"] {
            let [x, y, z] = mesh.vertices[id];
            let expected = if x <= 1. {
                0.2 * x.min(y)
            } else if y <= x - 1. {
                0.4 * y
            } else {
                0.2 * (x - 1.) + 0.2 * y
            };
            assert!(
                (z - expected - depth).abs() < 2e-6,
                "{x} {y} {z} vs {expected}"
            );
        }
    }
}
#[test]
fn off_center_cap_interior_redistributes_and_lifts() {
    let mut source = source(2, 2);
    for p in source.vertices.values_mut() {
        if p[0] == 1. && p[1] == 1. {
            p[0] = 0.5;
        }
        p[2] = 0.1 * p[0] + 0.2 * p[1];
    }
    let old_center = *source
        .vertices
        .iter()
        .find(|(_, p)| p[0] == 0.5 && p[1] == 1.)
        .unwrap()
        .0;
    let faces = source.faces.keys().copied().collect::<Vec<_>>();
    let plan = inset_curved_region::build(&source, &faces, &params(0.7, -0.1)).unwrap();
    let mesh = evaluate_reference(&plan).unwrap();
    assert!(!mesh.vertices.contains_key(&old_center));
    let cap_vertices = plan.output_roles["cap"]
        .iter()
        .flat_map(|id| mesh.faces[id].vertices.iter())
        .copied()
        .collect::<std::collections::BTreeSet<_>>();
    let inner = &plan.vertex_roles["inner"];
    let interior = cap_vertices
        .iter()
        .filter(|id| !inner.contains(id))
        .copied()
        .collect::<Vec<_>>();
    assert_eq!(interior.len(), 1);
    let p = mesh.vertices[&interior[0]];
    assert!((p[0] - 0.85).abs() < 1e-5, "{p:?}");
    assert!((p[2] - (0.1 * p[0] + 0.2 * p[1] - 0.1)).abs() < 1e-6);
    validate(&mesh).unwrap();
}
#[test]
fn bounds_folds_collapsed_width_and_incompatible_fields_reject() {
    let mut source = source(2, 1);
    let faces = source.faces.keys().copied().collect::<Vec<_>>();
    for width in [0., -0.1, 0.5, 0.6, f32::NAN] {
        assert!(inset_curved_region::build(&source, &faces, &params(width, 0.)).is_err());
    }
    let mut bad = params(0.1, 0.);
    bad.projection_normal = [0., 0., -1.];
    assert!(inset_curved_region::build(&source, &faces, &bad).is_err());
    bad = params(0.1, 0.);
    bad.rings.push(bad.rings[0].clone());
    assert!(inset_curved_region::build(&source, &faces, &bad).is_err());
    source.faces.get_mut(&faces[1]).unwrap().material = 2;
    assert!(inset_curved_region::build(&source, &faces, &params(0.1, 0.)).is_err());
}

#[test]
fn tiny_depth_cannot_disappear_after_large_translation() {
    let mut mesh = source(2, 1);
    for p in mesh.vertices.values_mut() {
        p[2] = 100000.;
    }
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let error = inset_curved_region::build(&mesh, &faces, &params(0.1, 1e-5))
        .unwrap_err()
        .to_string();
    assert!(error.contains("placement bound"), "{error}");
}

#[test]
fn tilted_chart_normal_is_normalized_and_width_is_physical_in_that_chart() {
    let mut mesh = source(2, 1);
    for p in mesh.vertices.values_mut() {
        p[2] = 0.5 * p[0];
    }
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let p = Params {
        projection_normal: [-5., 0., 10.],
        rings: vec![Ring {
            chart_width: 0.1,
            depth: 0.05,
        }],
    };
    let plan = inset_curved_region::build(&mesh, &faces, &p).unwrap();
    let result = evaluate_reference(&plan).unwrap();
    let root = 1.25_f32.sqrt();
    for id in &plan.vertex_roles["inner"] {
        let p = result.vertices[id];
        assert!(((-0.5 * p[0] + p[2]) / root - 0.05).abs() < 1e-6);
        let chart_x = (p[0] + 0.5 * p[2]) / root;
        assert!(chart_x >= 0.1 - 1e-6 && chart_x <= 2. * root - 0.1 + 1e-6);
        assert!(p[1] >= 0.1 - 1e-6 && p[1] <= 0.9 + 1e-6);
    }
}
