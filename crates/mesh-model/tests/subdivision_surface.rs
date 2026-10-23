use mesh_model::{subdivision_surface::*, *};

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
        regularization: 0.01,
        iterations: 256,
        tolerance: 1e-5,
        max_displacement: 0.5,
        max_error: 0.02,
    }
}
fn sample(mesh: &PolyMesh) -> Sample {
    let (&face, f) = mesh
        .faces
        .iter()
        .find(|(_, f)| {
            f.vertices.iter().all(|v| {
                let p = mesh.vertices[v];
                p[0] >= 1. && p[0] <= 3. && p[1] >= 1. && p[1] <= 3.
            })
        })
        .unwrap();
    let corner = f
        .vertices
        .iter()
        .position(|v| mesh.vertices[v][2] > 0.)
        .unwrap();
    Sample {
        face,
        corner: corner as u32,
        triangle: 0,
        barycentric: [1., 0., 0.],
    }
}
#[test]
fn handles_solve_and_preserve_fields() {
    let mesh = source();
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let s = sample(&mesh);
    let before = evaluate_samples(&mesh, std::slice::from_ref(&s)).unwrap()[0];
    let mut target = before.map(|x| x as f32);
    target[2] += 0.1;
    let (plan, report) = build_handles_with_report(
        &mesh,
        &faces,
        &[],
        &[Handle {
            sample: s.clone(),
            target,
        }],
        &params(),
    )
    .unwrap();
    assert!(report.converged);
    assert!(report.target_max_error < 0.02);
    assert!(report.objective < report.initial_objective);
    assert_eq!(plan.topology.faces, mesh.faces);
    assert_eq!(plan.topology.edges, mesh.edges);
    assert_eq!(plan.topology.game_attributes, mesh.game_attributes);
    for v in &plan.vertex_roles["boundary"] {
        assert_eq!(plan.topology.vertices[v], mesh.vertices[v]);
    }
    let actual = evaluate_samples(&plan.topology, &[s]).unwrap()[0];
    let err = (0..3)
        .map(|k| (actual[k] - f64::from(target[k])).powi(2))
        .sum::<f64>()
        .sqrt();
    assert_eq!(err, report.target_max_error);
    assert_eq!(evaluate_reference(&plan).unwrap(), plan.topology);
}
#[test]
fn samples_match_real_subdivide_boundary_and_interior() {
    let mesh = source();
    let plan = plan(
        &mesh,
        &Operation::Subdivide {
            faces: mesh.faces.keys().copied().collect(),
        },
    )
    .unwrap();
    let fine = evaluate_reference(&plan).unwrap();
    for (&face, f) in &mesh.faces {
        for c in 0..4 {
            for t in 0..2 {
                let s = Sample {
                    face,
                    corner: c,
                    triangle: t,
                    barycentric: [0.2, 0.3, 0.5],
                };
                let actual = evaluate_samples(&mesh, &[s]).unwrap()[0];
                let child = plan
                    .provenance
                    .iter()
                    .filter(|(_, p)| p.contains(&face))
                    .map(|(&id, _)| id)
                    .collect::<Vec<_>>()[c as usize];
                let q = &fine.faces[&child];
                assert_eq!(q.vertices[0], f.vertices[c as usize]);
                let tri = if t == 0 { [0, 1, 2] } else { [0, 2, 3] };
                for (k, actual_coordinate) in actual.iter().enumerate() {
                    let expected = tri
                        .iter()
                        .zip([0.2f32, 0.3, 0.5])
                        .map(|(&i, w)| {
                            f64::from(w)
                                / [0.2f32, 0.3, 0.5]
                                    .iter()
                                    .map(|&w| f64::from(w))
                                    .sum::<f64>()
                                * f64::from(fine.vertices[&q.vertices[i]][k])
                        })
                        .sum::<f64>();
                    assert_eq!(*actual_coordinate, expected);
                }
            }
        }
    }
}
#[test]
fn infeasible_pins_duplicates_and_invalid_samples_reject_atomically() {
    let mesh = source();
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let s = sample(&mesh);
    let h = Handle {
        sample: s.clone(),
        target: [2., 2., 100.],
    };
    assert!(build_handles(&mesh, &faces, &[], std::slice::from_ref(&h), &params()).is_err());
    assert!(
        build_handles(
            &mesh,
            &faces,
            &mesh.vertices.keys().copied().collect::<Vec<_>>(),
            std::slice::from_ref(&h),
            &params()
        )
        .is_err()
    );
    assert!(build_handles(&mesh, &faces, &[], &[h.clone(), h], &params()).is_err());
    let mut bad = s;
    bad.triangle = 2;
    assert!(evaluate_samples(&mesh, &[bad]).is_err());
}
#[test]
fn malformed_public_mesh_and_precision_reject_without_panics() {
    let mesh = source();
    let s = sample(&mesh);
    let mut broken = mesh.clone();
    broken.vertices.remove(&broken.faces[&s.face].vertices[0]);
    assert!(evaluate_samples(&broken, std::slice::from_ref(&s)).is_err());
    assert!(evaluate_samples(&mesh, &[]).is_err());
    let mut shifted = mesh.clone();
    for p in shifted.vertices.values_mut() {
        for x in p {
            x.clone_from(&(*x + 1e7));
        }
    }
    assert!(evaluate_samples(&shifted, &[s]).is_err());
}
#[test]
fn one_free_vertex_matches_independent_inverse_quadratic() {
    let mesh = source();
    let s = sample(&mesh);
    let center = mesh.faces[&s.face].vertices[s.corner as usize];
    let faces = mesh
        .faces
        .iter()
        .filter(|(_, f)| {
            f.vertices.iter().all(|v| {
                let p = mesh.vertices[v];
                p[0] >= 1. && p[0] <= 3. && p[1] >= 1. && p[1] <= 3.
            })
        })
        .map(|(&f, _)| f)
        .collect::<Vec<_>>();
    let before = evaluate_samples(&mesh, std::slice::from_ref(&s)).unwrap()[0];
    let mut target = before.map(|x| x as f32);
    target[2] += 0.1;
    let (plan, r) = build_handles_with_report(
        &mesh,
        &faces,
        &[],
        &[Handle {
            sample: s.clone(),
            target,
        }],
        &params(),
    )
    .unwrap();
    let a = 9. / 16.;
    let expected = f64::from(mesh.vertices[&center][2])
        + a * (f64::from(target[2]) - before[2]) / (a * a + f64::from(params().regularization));
    assert!((f64::from(plan.topology.vertices[&center][2]) - expected).abs() < 1e-6);
    assert_eq!(plan.vertex_roles["moved"], vec![center]);
    assert!(r.max_displacement <= f64::from(params().max_displacement));
    let mut p = params();
    p.max_displacement = 0.01;
    p.max_error = 0.2;
    let (_, r) =
        build_handles_with_report(&mesh, &faces, &[], &[Handle { sample: s, target }], &p).unwrap();
    assert!(r.max_displacement <= f64::from(p.max_displacement));
}
#[test]
fn extraordinary_samples_match_ordinary_subdivision() {
    let mut flat = source();
    for p in flat.vertices.values_mut() {
        p[2] = 0.;
    }
    let faces = flat.faces.keys().copied().collect::<Vec<_>>();
    let mesh = solved_quad_junction::build(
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
    let fine = evaluate_reference(
        &plan(
            &mesh,
            &Operation::Subdivide {
                faces: mesh.faces.keys().copied().collect(),
            },
        )
        .unwrap(),
    )
    .unwrap();
    let mut degrees = vec![];
    for (&v, p) in &mesh.vertices {
        let degree = mesh
            .edges
            .values()
            .filter(|e| e.vertices.contains(&v))
            .count();
        if degree == 3 || degree == 5 {
            let (&face, f) = mesh
                .faces
                .iter()
                .find(|(_, f)| f.vertices.contains(&v))
                .unwrap();
            let c = f.vertices.iter().position(|&x| x == v).unwrap();
            let actual = evaluate_samples(
                &mesh,
                &[Sample {
                    face,
                    corner: c as u32,
                    triangle: 0,
                    barycentric: [1., 0., 0.],
                }],
            )
            .unwrap()[0];
            assert_eq!(actual, fine.vertices[&v].map(f64::from));
            degrees.push(degree);
            assert!(p.iter().all(|v| v.is_finite()));
        }
    }
    assert!(degrees.contains(&3) && degrees.contains(&5));
}
#[test]
fn insufficient_iterations_and_relevant_crease_reject() {
    let mesh = source();
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let s = sample(&mesh);
    let mut target =
        evaluate_samples(&mesh, std::slice::from_ref(&s)).unwrap()[0].map(|x| x as f32);
    target[2] += 0.1;
    let h = Handle {
        sample: s.clone(),
        target,
    };
    let mut p = params();
    p.iterations = 1;
    p.tolerance = 1e-9;
    let error = build_handles(&mesh, &faces, &[], std::slice::from_ref(&h), &p).unwrap_err();
    let diagnostic = error.diagnostic();
    assert_eq!(diagnostic.code, diagnostics::DiagnosticCode::NonConvergence);
    assert_eq!(diagnostic.field.as_deref(), Some("solver.tolerance"));
    assert!(diagnostic.observed.unwrap() > diagnostic.required.unwrap().maximum.unwrap());
    let mut creased = mesh.clone();
    let v = mesh.faces[&s.face].vertices[s.corner as usize];
    creased
        .edges
        .values_mut()
        .find(|e| e.vertices.contains(&v))
        .unwrap()
        .crease = 1.;
    assert!(evaluate_samples(&creased, &[s]).is_err());
    assert!(build_handles(&creased, &faces, &[], &[h], &params()).is_err());
}
#[test]
fn quantization_budget_accepts_translated_thin_patch_and_rejects_tight_budget() {
    let mut mesh = source();
    let s = sample(&mesh);
    let center = mesh.faces[&s.face].vertices[s.corner as usize];
    let faces = mesh
        .faces
        .iter()
        .filter(|(_, f)| {
            f.vertices.iter().all(|v| {
                let p = mesh.vertices[v];
                (1. ..=3.).contains(&p[0]) && (1. ..=3.).contains(&p[1])
            })
        })
        .map(|(&id, _)| id)
        .collect::<Vec<_>>();
    for p in mesh.vertices.values_mut() {
        *p = [
            (0.2 + 0.009 * f64::from(p[0])) as f32,
            (0.6 + 0.009 * f64::from(p[1])) as f32,
            0.3,
        ];
    }
    let pin = mesh.faces[&faces[0]]
        .vertices
        .iter()
        .copied()
        .find(|&v| v != center)
        .unwrap();
    let baseline = evaluate_samples(&mesh, std::slice::from_ref(&s)).unwrap()[0];
    let mut target = baseline.map(|x| x as f32);
    target[1] += 0.0012;
    target[2] += 0.0004;
    let h = Handle { sample: s, target };
    let mut p = params();
    p.tolerance = 1e-4;
    p.max_displacement = 0.004;
    p.max_error = 0.0001;
    let (result, report) =
        build_handles_with_report(&mesh, &faces, &[pin], std::slice::from_ref(&h), &p).unwrap();
    assert!(report.max_quantization_error > report.normalization_edge_length * 2e-6);
    assert_eq!(
        report.normalized_quantization_error,
        report.max_quantization_error / report.normalization_edge_length
    );
    assert!(report.normalized_quantization_error <= f64::from(p.tolerance) * 0.5);
    assert!(report.projected_residual <= f64::from(p.tolerance));
    assert_eq!(result.topology.vertices[&pin], mesh.vertices[&pin]);
    let a = 9f64 / 16.;
    let desired = std::array::from_fn::<_, 3, _>(|k| {
        f64::from(mesh.vertices[&center][k])
            + a * (f64::from(target[k]) - baseline[k]) / (a * a + f64::from(p.regularization))
    });
    let quantization = (0..3)
        .map(|k| (desired[k] - f64::from(result.topology.vertices[&center][k])).powi(2))
        .sum::<f64>()
        .sqrt();
    assert!((report.max_quantization_error - quantization).abs() < 1e-14);
    // Independent actual subdivision, including its f32 stencil rounding.
    let subdivided = evaluate_reference(
        &plan(
            &result.topology,
            &Operation::Subdivide {
                faces: mesh.faces.keys().copied().collect(),
            },
        )
        .unwrap(),
    )
    .unwrap();
    let actual = subdivided.vertices[&center];
    let error = (0..3)
        .map(|k| (f64::from(actual[k]) - f64::from(target[k])).powi(2))
        .sum::<f64>()
        .sqrt();
    assert_eq!(report.target_max_error, error);
    p.tolerance = 1e-7;
    let error = build_handles(&mesh, &faces, &[pin], &[h], &p)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("quantization exceeds requested convergence budget"),
        "{error}"
    );
}
