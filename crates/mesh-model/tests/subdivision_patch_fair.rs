use mesh_model::{subdivision_patch_fair::*, *};
use std::collections::BTreeSet;
fn source() -> PolyMesh {
    let mut text = String::new();
    for y in 0..5 {
        for x in 0..5 {
            let z = 0.;
            text.push_str(&format!("v {x} {y} {z}\n"));
        }
    }
    for y in 0..4 {
        for x in 0..4 {
            let a = y * 5 + x + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 6, a + 5));
        }
    }
    let mut mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for p in mesh.vertices.values_mut() {
        if p[0] == 2. && p[1] == 2. {
            p[2] = 0.4;
        }
    }
    for f in mesh.faces.values_mut() {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    }
    mesh
}
fn params() -> Params {
    Params {
        strength: 0.9,
        iterations: 256,
        tolerance: 0.00001,
        max_displacement: 0.5,
    }
}
fn oracle(mesh: &PolyMesh, interior: &[VertexId]) -> f64 {
    let subdivision = plan(
        mesh,
        &Operation::Subdivide {
            faces: mesh.faces.keys().copied().collect(),
        },
    )
    .unwrap();
    let fine = evaluate_reference(&subdivision).unwrap();
    let neighbors = |v: VertexId| {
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
fn fairing_measurably_improves_actual_finite_subdivision_preserving_pins_and_fields() {
    let mut mesh = source();
    for (&id, f) in &mut mesh.faces {
        f.material = 7;
        f.shading = FaceShading::Smooth;
        mesh.game_attributes
            .colors
            .insert(id, vec![[0.2, 0.3, 0.4, 1.]; 4]);
    }
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let pin = *mesh
        .vertices
        .iter()
        .find(|(_, p)| **p == [1., 1., 0.])
        .unwrap()
        .0;
    let (result, report) = build_with_report(&mesh, &faces, &[pin], &params()).unwrap();
    assert!(report.converged);
    assert!(report.bending < report.initial_bending);
    assert!(report.objective < report.initial_objective);
    assert_eq!((report.vertex_samples, report.edge_samples), (9, 12));
    assert_eq!(result.topology.faces, mesh.faces);
    assert_eq!(result.topology.edges, mesh.edges);
    assert_eq!(result.topology.game_attributes, mesh.game_attributes);
    assert_eq!(result.topology.vertices[&pin], mesh.vertices[&pin]);
    for v in &result.vertex_roles["boundary"] {
        assert_eq!(result.topology.vertices[v], mesh.vertices[v]);
    }
    let before = oracle(&mesh, &result.vertex_roles["interior"]);
    let after = oracle(&result.topology, &result.vertex_roles["interior"]);
    assert!((before - report.initial_bending).abs() < 1e-7);
    assert!((after - report.bending).abs() < 1e-7);
    assert!(after < before * 0.9);
    assert_eq!(evaluate_reference(&result).unwrap(), result.topology);
}
#[test]
fn rejects_ineffective_pinned_and_insufficient_budget_requests() {
    let mesh = source();
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let mut p = params();
    p.iterations = 1;
    p.tolerance = 1e-8;
    assert!(build(&mesh, &faces, &[], &p).is_err());
    let all = mesh.vertices.keys().copied().collect::<Vec<_>>();
    assert!(build(&mesh, &faces, &all, &params()).is_err());
    let mut flat = mesh.clone();
    for p in flat.vertices.values_mut() {
        p[2] = 0.;
    }
    assert!(build(&flat, &faces, &[], &params()).is_err());
    let mut creased = mesh.clone();
    let interior = creased
        .edges
        .values_mut()
        .find(|e| {
            e.vertices.iter().all(|v| {
                let p = mesh.vertices[v];
                p[0] > 0. && p[0] < 4. && p[1] > 0. && p[1] < 4.
            })
        })
        .unwrap();
    interior.crease = 1.;
    assert!(build(&creased, &faces, &[], &params()).is_err());
}
#[test]
fn one_free_vertex_matches_independent_quadratic_and_keeps_connected_exterior_exact() {
    let mesh = source();
    let faces = mesh
        .faces
        .iter()
        .filter(|(_, f)| {
            f.vertices.iter().all(|v| {
                let p = mesh.vertices[v];
                (1.0..=3.0).contains(&p[0]) && (1.0..=3.0).contains(&p[1])
            })
        })
        .map(|(&id, _)| id)
        .collect::<Vec<_>>();
    assert_eq!(faces.len(), 4);
    let (plan, report) = build_with_report(&mesh, &faces, &[], &params()).unwrap();
    assert_eq!((report.vertex_samples, report.edge_samples), (1, 0));
    let center = *mesh.vertices.iter().find(|(_, p)| p[2] > 0.).unwrap().0;
    // One regular CC vertex sample has center coefficient9/16-3/8=3/16.
    let w = f64::from(params().strength);
    let expected =
        (1. - w) * f64::from(mesh.vertices[&center][2]) / ((1. - w) + w * (3f64 / 16.).powi(2));
    assert!((f64::from(plan.topology.vertices[&center][2]) - expected).abs() < 1e-6);
    assert_eq!(plan.vertex_roles["moved"], vec![center]);
    for (&v, &position) in &mesh.vertices {
        if v != center {
            assert_eq!(plan.topology.vertices[&v], position);
        }
    }
    assert_eq!(plan.topology.faces, mesh.faces);
    assert_eq!(plan.topology.edges, mesh.edges);
}
#[test]
fn supports_irregular_three_and_five_valence_samples() {
    let mut flat = source();
    for p in flat.vertices.values_mut() {
        p[2] = 0.;
    }
    let faces = flat.faces.keys().copied().collect::<Vec<_>>();
    let mut irregular = solved_quad_junction::build(
        &flat,
        &faces,
        &solved_quad_junction::Params {
            boundary_anchor: [0., 0., 0.],
            anchor_tolerance: 0.0001,
            topology: solved_quad_junction::Topology::HorizontalPoleQuartet {},
            iterations: 512,
            tolerance: 0.00001,
            reference: None,
        },
    )
    .unwrap()
    .topology;
    let center = *irregular
        .vertices
        .iter()
        .min_by(|a, b| {
            let d = |p: &[f32; 3]| (p[0] - 2.).powi(2) + (p[1] - 2.).powi(2);
            d(a.1).total_cmp(&d(b.1))
        })
        .unwrap()
        .0;
    irregular.vertices.get_mut(&center).unwrap()[2] = 0.3;
    for f in irregular.faces.values_mut() {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    }
    let faces = irregular.faces.keys().copied().collect::<Vec<_>>();
    let (plan, report) = build_with_report(&irregular, &faces, &[], &params()).unwrap();
    assert!(report.bending < report.initial_bending);
    let before = oracle(&irregular, &plan.vertex_roles["interior"]);
    let after = oracle(&plan.topology, &plan.vertex_roles["interior"]);
    assert!(
        (before - report.initial_bending * report.normalization_edge_length.powi(2)).abs() < 1e-7
    );
    assert!((after - report.bending * report.normalization_edge_length.powi(2)).abs() < 1e-7);
    assert!(after < before);
    let degrees = plan.vertex_roles["interior"]
        .iter()
        .map(|v| {
            irregular
                .edges
                .values()
                .filter(|e| e.vertices.contains(v))
                .count()
        })
        .collect::<Vec<_>>();
    assert!(degrees.contains(&3) && degrees.contains(&5));
}
#[test]
fn active_displacement_bound_remains_strict_on_represented_points() {
    let mesh = source();
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let mut p = params();
    p.max_displacement = 0.01;
    let (plan, report) = build_with_report(&mesh, &faces, &[], &p).unwrap();
    assert!(report.max_displacement <= f64::from(p.max_displacement));
    assert!(report.bending < report.initial_bending);
    for (&v, &point) in &mesh.vertices {
        let actual = plan.topology.vertices[&v];
        let d = (0..3)
            .map(|k| (f64::from(point[k]) - f64::from(actual[k])).powi(2))
            .sum::<f64>()
            .sqrt();
        assert!(d <= f64::from(p.max_displacement));
    }
}
