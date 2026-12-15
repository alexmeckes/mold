//! Real-adapter recipe checks with independent geometry expectations.
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;
use std::collections::BTreeSet;

fn fixture(text: &str) -> PolyMesh {
    obj::import_obj(text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh
}
fn compare(source: &PolyMesh, operation: Operation) -> (PolyMesh, OperationPlan) {
    let context = GpuContext::new().unwrap();
    eprintln!(
        "quad shape control actual adapter: {:?}; backend: {:?}; device: {:?}",
        context.adapter_info().name,
        context.adapter_info().backend,
        context.adapter_info().device_type
    );
    let executor = GpuModelExecutor::new(&context).unwrap();
    let plan = plan(source, &operation).unwrap();
    let expected = evaluate_reference(&plan).unwrap();
    let result = executor
        .evaluate(&context, &plan)
        .unwrap()
        .finish(&context)
        .unwrap();
    assert_eq!(result.mesh(), &expected);
    validate(result.mesh()).unwrap();
    (expected, plan)
}
fn strip() -> PolyMesh {
    let mut mesh = fixture(include_str!(
        "../../../docs/examples/quad-support-strip.obj"
    ));
    for p in mesh.vertices.values_mut() {
        p[2] = 0.015 * p[0] * p[0];
    }
    mesh
}
fn insertion(source: &PolyMesh) -> Operation {
    Operation::SolvedQuadStripInsert {
        faces: source.faces.keys().copied().collect(),
        params: solved_quad_strip_insert::Params {
            start_anchor: [1., 0., 0.015],
            end_anchor: [3., 1., 0.135],
            anchor_tolerance: 0.00001,
            max_distance: 0.1,
        },
    }
}
#[test]
fn actual_gpu_constructs_longer_support_row_on_curved_strip() {
    let source = strip();
    let (mesh, plan) = compare(&source, insertion(&source));
    assert_eq!(mesh.faces.len(), 8);
    assert_eq!(plan.output_roles["core"].len(), 6);
    assert_eq!(plan.edge_roles["row"].len(), 5);
    for (&v, &p) in &source.vertices {
        assert_eq!(mesh.vertices[&v], p);
    }
    // Independent solution of the regular strip's longitudinal harmonic system.
    for (&v, x) in
        plan.vertex_roles["row"][1..5]
            .iter()
            .zip([6. / 7., 11. / 7., 17. / 7., 22. / 7.])
    {
        assert!((f64::from(mesh.vertices[&v][0]) - x).abs() < 2e-7);
        assert_eq!(mesh.vertices[&v][1], 0.5);
    }
}
#[test]
fn actual_gpu_profiles_physical_row_spacing_with_pin_tapers() {
    let source = strip();
    let inserted = plan(&source, &insertion(&source)).unwrap();
    let source = evaluate_reference(&inserted).unwrap();
    let row = &inserted.vertex_roles["row"];
    let controls = profile_quad_row::Params {
        cyclic: None,
        start_anchor: Some(source.vertices[&row[0]]),
        anchor_tolerance: 0.00001,
        pin_anchors: vec![source.vertices[&row[2]]],
        rails: row[1..5]
            .iter()
            .filter(|&&v| v != row[2])
            .map(|&v| {
                let toward = source
                    .edges
                    .values()
                    .filter(|e| e.vertices.contains(&v))
                    .find_map(|e| e.vertices.iter().copied().find(|v| !row.contains(v)))
                    .unwrap();
                profile_quad_row::Rail {
                    vertex_anchor: source.vertices[&v],
                    toward_anchor: source.vertices[&toward],
                }
            })
            .collect(),
        profile: vec![
            profile_quad_row::Sample {
                at: 0.,
                distance: 0.01,
            },
            profile_quad_row::Sample {
                at: 1.,
                distance: 0.03,
            },
        ],
        taper_length: 1.2,
        max_distance: 0.1,
    };
    let (mesh, result) = compare(
        &source,
        Operation::ProfileQuadRow {
            edges: inserted.edge_roles["row"].clone(),
            params: Box::new(controls.clone()),
        },
    );
    assert_eq!(mesh.faces, source.faces);
    assert_eq!(mesh.edges, source.edges);
    assert_eq!(mesh.game_attributes, source.game_attributes);
    assert_eq!(result.vertex_roles["moved"].len(), 3);
    let length = |a: [f32; 3], b: [f32; 3]| {
        (0..3)
            .map(|k| (f64::from(a[k]) - f64::from(b[k])).powi(2))
            .sum::<f64>()
            .sqrt()
    };
    let mut arc = vec![0.];
    for pair in row.windows(2) {
        arc.push(
            arc.last().unwrap() + length(source.vertices[&pair[0]], source.vertices[&pair[1]]),
        );
    }
    for (i, &v) in row.iter().enumerate() {
        if [0, 2, 5].contains(&i) {
            assert_eq!(mesh.vertices[&v], source.vertices[&v]);
            continue;
        }
        let nearest = [0, 2, 5]
            .iter()
            .map(|&j| (arc[i] - arc[j]).abs())
            .fold(f64::INFINITY, f64::min);
        let distance = (f64::from(controls.profile[0].distance) * (1. - arc[i] / arc[5])
            + f64::from(controls.profile[1].distance) * arc[i] / arc[5])
            * (nearest / f64::from(controls.taper_length)).min(1.);
        let rail = controls
            .rails
            .iter()
            .find(|r| r.vertex_anchor == source.vertices[&v])
            .unwrap();
        let l = length(rail.vertex_anchor, rail.toward_anchor);
        for k in 0..3 {
            let expected = f64::from(rail.vertex_anchor[k])
                + (f64::from(rail.toward_anchor[k]) - f64::from(rail.vertex_anchor[k])) / l
                    * distance;
            assert!((f64::from(mesh.vertices[&v][k]) - expected).abs() < 1e-7);
        }
    }
    for (&v, &p) in &source.vertices {
        if !result.vertex_roles["moved"].contains(&v) {
            assert_eq!(mesh.vertices[&v], p);
        }
    }
}
#[test]
fn actual_gpu_propagates_two_hop_pole_pair_without_position_changes() {
    let source = fixture(include_str!("../../../docs/examples/pole-route-source.obj"));
    let seed = queries::evaluate(
        &source,
        &queries::Query::EdgeBounds {
            min: [-0.151, 0.999, -0.001],
            max: [1.142, 1.351, 0.001],
            mode: queries::BoundsMode::Contained,
        },
    )
    .unwrap();
    assert_eq!(seed.edges.len(), 1);
    let (mesh, result) = compare(
        &source,
        Operation::QuadPoleRoute {
            edge: seed.edges[0],
            params: quad_pole_route::Params {
                steps: vec![
                    quad_pole_route::Step {
                        endpoints: [[-0.15, 1., 0.], [1.1408955, 1.3498508, 0.]],
                        rotation: 1,
                    },
                    quad_pole_route::Step {
                        endpoints: [[-1.15, 0., 0.], [0., 0., 0.]],
                        rotation: 1,
                    },
                ],
                anchor_tolerance: 0.00001,
                max_distance: 0.01,
            },
        },
    );
    assert_eq!(mesh.vertices, source.vertices);
    assert_eq!(mesh.faces.len(), source.faces.len());
    assert_eq!(mesh.edges.len(), source.edges.len());
    assert_eq!(result.edge_roles["path"].len(), 2);
    for (role, p, degree) in [
        ("pole_3", [-1.15, 0., 0.], 3),
        ("pole_5", [-1., -1., 0.], 5),
    ] {
        let v = *source.vertices.iter().find(|(_, q)| **q == p).unwrap().0;
        assert_eq!(result.vertex_roles[role], vec![v]);
        assert_eq!(
            mesh.edges
                .values()
                .filter(|e| e.vertices.contains(&v))
                .count(),
            degree
        );
    }
    for (&id, face) in &source.faces {
        if !result.output_roles["patch"].contains(&id) {
            assert_eq!(&mesh.faces[&id], face);
        }
    }
}
fn finite_cc_bending(mesh: &PolyMesh, interior: &[VertexId]) -> f64 {
    let p = plan(
        mesh,
        &Operation::Subdivide {
            faces: mesh.faces.keys().copied().collect(),
        },
    )
    .unwrap();
    let fine = evaluate_reference(&p).unwrap();
    let neighbors = |v| {
        fine.edges
            .values()
            .filter(|e| e.vertices.contains(&v))
            .map(|e| {
                if e.vertices[0] == v {
                    e.vertices[1]
                } else {
                    e.vertices[0]
                }
            })
            .collect::<BTreeSet<_>>()
    };
    let mut samples = interior.to_vec();
    for edge in mesh
        .edges
        .values()
        .filter(|e| e.vertices.iter().all(|v| interior.contains(v)))
    {
        let a = neighbors(edge.vertices[0]);
        let b = neighbors(edge.vertices[1]);
        let common = a.intersection(&b).copied().collect::<Vec<_>>();
        assert_eq!(common.len(), 1);
        samples.push(common[0]);
    }
    samples
        .iter()
        .map(|&v| {
            let ns = neighbors(v);
            (0..3)
                .map(|k| {
                    let mean = ns
                        .iter()
                        .map(|n| f64::from(fine.vertices[n][k]))
                        .sum::<f64>()
                        / ns.len() as f64;
                    (f64::from(fine.vertices[&v][k]) - mean).powi(2)
                })
                .sum::<f64>()
        })
        .sum::<f64>()
        / samples.len() as f64
}
#[test]
fn actual_gpu_fairs_finite_subdivision_samples_with_fixed_landmark() {
    let mut text = String::new();
    for y in 0..5 {
        for x in 0..5 {
            text.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for y in 0..4 {
        for x in 0..4 {
            let a = y * 5 + x + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 6, a + 5));
        }
    }
    let mut source = fixture(&text);
    for p in source.vertices.values_mut() {
        if p[0] == 2. && p[1] == 2. {
            p[2] = 0.4;
        }
    }
    for face in source.faces.values_mut() {
        face.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    }
    let pin = *source
        .vertices
        .iter()
        .find(|(_, p)| **p == [1., 1., 0.])
        .unwrap()
        .0;
    let (mesh, result) = compare(
        &source,
        Operation::SubdivisionPatchFair {
            faces: source.faces.keys().copied().collect(),
            pins: vec![pin],
            params: subdivision_patch_fair::Params {
                strength: 0.9,
                iterations: 256,
                tolerance: 0.00001,
                max_displacement: 0.5,
            },
        },
    );
    assert_eq!(mesh.faces, source.faces);
    assert_eq!(mesh.edges, source.edges);
    assert_eq!(mesh.game_attributes, source.game_attributes);
    assert_eq!(mesh.vertices[&pin], source.vertices[&pin]);
    for &v in &result.vertex_roles["boundary"] {
        assert_eq!(mesh.vertices[&v], source.vertices[&v]);
    }
    let before = finite_cc_bending(&source, &result.vertex_roles["interior"]);
    let after = finite_cc_bending(&mesh, &result.vertex_roles["interior"]);
    assert!(after < before * 0.9, "{after} vs {before}");
}
