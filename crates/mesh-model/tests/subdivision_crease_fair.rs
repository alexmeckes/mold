use mesh_model::{subdivision_crease_fair::*, *};
use std::collections::BTreeSet;
fn source() -> PolyMesh {
    let mut text = String::new();
    for y in 0..9 {
        for x in 0..9 {
            let z = 0.;
            text.push_str(&format!("v {x} {y} {z}\n"));
        }
    }
    for y in 0..8 {
        for x in 0..8 {
            let a = y * 9 + x + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 10, a + 9));
        }
    }
    let mut mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for p in mesh.vertices.values_mut() {
        if p[0] == 2. && p[1] == 4. {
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
fn oracle(mesh: &PolyMesh, interior: &[VertexId], rails: &[VertexId], fractional: bool) -> f64 {
    let subdivision = plan(
        mesh,
        &if fractional {
            Operation::SubdivideSemiSharp {
                faces: mesh.faces.keys().copied().collect(),
                decay: 0.,
            }
        } else {
            Operation::Subdivide {
                faces: mesh.faces.keys().copied().collect(),
            }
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
    let mut samples = interior
        .iter()
        .copied()
        .filter(|v| !rails.contains(v))
        .collect::<Vec<_>>();
    for edge in mesh
        .edges
        .values()
        .filter(|e| e.crease == 0. && e.vertices.iter().all(|v| interior.contains(v)))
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
fn binary_and_fractional_rails_match_real_subdivision_and_stay_exact() {
    for (weight, dart) in [(1., false), (0.5, false), (1., true)] {
        let mut mesh = source();
        // A curved authored rail makes the crease/dart masks distinguishable
        // from smooth masks; a straight regular rail would hide that error.
        for point in mesh.vertices.values_mut() {
            if point[0] == 4. {
                point[2] = 0.005 * (point[1] - 4.).powi(2);
            }
        }
        for edge in mesh.edges.values_mut() {
            if edge
                .vertices
                .iter()
                .all(|v| mesh.vertices[v][0] == 4. && (!dart || mesh.vertices[v][1] >= 4.))
            {
                edge.crease = weight;
            }
        }
        let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
        let (plan, report) = build_with_report(&mesh, &faces, &[], &params()).unwrap();
        for role in ["boundary", "protected"] {
            for v in &plan.vertex_roles[role] {
                assert_eq!(plan.topology.vertices[v], mesh.vertices[v]);
            }
        }
        assert_eq!(mesh.edges, plan.topology.edges);
        assert_eq!(mesh.faces, plan.topology.faces);
        assert_eq!(mesh.game_attributes, plan.topology.game_attributes);
        assert!(report.bending < 0.99 * report.initial_bending);
        let before = oracle(
            &mesh,
            &plan.vertex_roles["interior"],
            &plan.vertex_roles["crease"],
            weight < 1.,
        );
        let after = oracle(
            &plan.topology,
            &plan.vertex_roles["interior"],
            &plan.vertex_roles["crease"],
            weight < 1.,
        );
        assert!(
            (before - report.initial_bending * report.normalization_edge_length.powi(2)).abs()
                < 1e-7
        );
        assert!((after - report.bending * report.normalization_edge_length.powi(2)).abs() < 1e-7);
        let refined = |m: &PolyMesh| {
            let op = Operation::SubdivideSemiSharp {
                faces: faces.clone(),
                decay: 0.,
            };
            evaluate_reference(&mesh_model::plan(m, &op).unwrap()).unwrap()
        };
        let a = refined(&mesh);
        let b = refined(&plan.topology);
        for v in &plan.vertex_roles["crease"] {
            assert_eq!(a.vertices[v], b.vertices[v]);
        }
        let neighbors = |v: VertexId| {
            a.edges
                .values()
                .filter(|e| e.vertices.contains(&v))
                .flat_map(|e| e.vertices)
                .filter(|n| *n != v)
                .collect::<BTreeSet<_>>()
        };
        for e in mesh.edges.values().filter(|e| e.crease > 0.) {
            let first = neighbors(e.vertices[0]);
            let second = neighbors(e.vertices[1]);
            let common = first.intersection(&second).copied().collect::<Vec<_>>();
            assert_eq!(common.len(), 1);
            assert_eq!(a.vertices[&common[0]], b.vertices[&common[0]]);
        }
        assert_eq!(evaluate_reference(&plan).unwrap(), plan.topology);
    }
}

#[test]
fn rejects_infeasible_and_ineffective_requests_without_mutation() {
    let mesh = source();
    let original = mesh.clone();
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let mut p = params();
    p.iterations = 1;
    p.tolerance = 1e-8;
    assert!(build(&mesh, &faces, &[], &p).is_err());
    let all = mesh.vertices.keys().copied().collect::<Vec<_>>();
    assert!(build(&mesh, &faces, &all, &params()).is_err());
    let mut flat = mesh.clone();
    for point in flat.vertices.values_mut() {
        point[2] = 0.;
    }
    assert!(build(&flat, &faces, &[], &params()).is_err());
    let mut invalid = mesh.clone();
    invalid.edges.values_mut().next().unwrap().crease = f32::NAN;
    assert!(build(&invalid, &faces, &[], &params()).is_err());
    let mut creased = mesh.clone();
    for edge in creased.edges.values_mut() {
        edge.crease = 1.;
    }
    assert!(build(&creased, &faces, &[], &params()).is_err());
    assert_eq!(mesh, original);
}
#[test]
fn represented_displacement_and_separate_pins_stay_exact() {
    let mesh = source();
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let pin = *mesh
        .vertices
        .iter()
        .find(|(_, p)| **p == [1., 1., 0.])
        .unwrap()
        .0;
    let mut p = params();
    p.max_displacement = 0.01;
    let (result, report) = build_with_report(&mesh, &faces, &[pin], &p).unwrap();
    assert_eq!(result.topology.vertices[&pin], mesh.vertices[&pin]);
    assert!(report.max_displacement <= f64::from(p.max_displacement));
    assert!(report.bending < report.initial_bending);
    let mut far = mesh.clone();
    for v in far.vertices.values_mut() {
        v[0] += 1e8;
    }
    assert!(build(&far, &faces, &[], &params()).is_err());
}
