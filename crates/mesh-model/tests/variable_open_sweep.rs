use mesh_model::*;

fn params() -> VariableOpenSweepParams {
    VariableOpenSweepParams {
        path: vec![[0., 0., 0.], [0., 3., 0.]],
        initial_up: [0., 0., 1.],
        stations: [0., 3.]
            .into_iter()
            .map(|distance| OpenSweepStation {
                distance,
                rotation_degrees: 0.,
                section: vec![[-1., 0.], [-1., -1.], [1., -1.], [1., 0.]],
            })
            .collect(),
        topology: SurfaceTopology::Quads,
        material: 8,
    }
}
fn build(p: VariableOpenSweepParams) -> Result<OperationPlan, ModelError> {
    plan(
        &PolyMesh::default(),
        &Operation::VariableOpenSweep { params: p },
    )
}
fn area(m: &PolyMesh) -> f64 {
    m.faces
        .values()
        .map(|f| {
            let v = f
                .vertices
                .iter()
                .map(|id| m.vertices[id].map(f64::from))
                .collect::<Vec<_>>();
            (1..v.len() - 1)
                .map(|i| {
                    let a: [f64; 3] = std::array::from_fn(|k| v[i][k] - v[0][k]);
                    let b: [f64; 3] = std::array::from_fn(|k| v[i + 1][k] - v[0][k]);
                    let n = [
                        a[1] * b[2] - a[2] * b[1],
                        a[2] * b[0] - a[0] * b[2],
                        a[0] * b[1] - a[1] * b[0],
                    ];
                    n[0].hypot(n[1]).hypot(n[2]) / 2.
                })
                .sum::<f64>()
        })
        .sum()
}
#[test]
fn physical_u_section_roles_and_quad_shell_composition() {
    let p = build(params()).unwrap();
    let m = evaluate_reference(&p).unwrap();
    assert_eq!(m.vertices.len(), 8);
    assert_eq!(m.faces.len(), 3);
    assert_eq!(m.vertices[&p.vertex_roles["start"][1]], [1., 0., -1.]);
    assert_eq!(p.edge_roles["left"].len(), 1);
    assert_eq!(p.edge_roles["start"].len(), 3);
    assert!((area(&m) - 12.).abs() < 1e-12);
    assert!(
        m.faces
            .values()
            .all(|f| f.material == 8 && f.quad_diagonal == Some(QuadDiagonal::ZeroTwo))
    );
    // The original authored 0.1 thickness remains an expected precision rejection.
    let rejected = plan(
        &m,
        &Operation::QuadShell {
            faces: p.output_roles["surface"].clone(),
            params: quad_shell::QuadShellParams {
                thickness: 0.1,
                placement: variable_shell::ShellPlacement::Centered,
                weights: vec![],
            },
        },
    )
    .unwrap_err();
    let rejection = rejected.to_string();
    assert!(
        rejection.contains("dimension-relative f32 placement bound"),
        "{rejection}"
    );
    eprintln!("authored U-section centered shell thickness=0.1 expected rejection: {rejection}");
    // A separate, exactly representable thickness is an accepted composition control.
    let shell = plan(
        &m,
        &Operation::QuadShell {
            faces: p.output_roles["surface"].clone(),
            params: quad_shell::QuadShellParams {
                thickness: 0.25,
                placement: variable_shell::ShellPlacement::Centered,
                weights: vec![],
            },
        },
    )
    .unwrap();
    let solid = evaluate_reference(&shell).unwrap();
    assert!(solid.faces.values().all(|f| f.vertices.len() == 4));
}
#[test]
fn changing_sections_has_independent_positions_and_area() {
    let mut p = params();
    p.stations[1].section = vec![[-2., 0.], [-2., -1.], [2., -1.], [2., 0.]];
    let out = build(p).unwrap();
    let m = evaluate_reference(&out).unwrap();
    assert_eq!(m.vertices[&out.vertex_roles["end"][2]], [-2., 3., -1.]);
    assert!((area(&m) - (9. + 2. * 10_f64.sqrt())).abs() < 1e-6);
}
#[test]
fn malformed_station_domains_frames_and_precision_reject() {
    let mut cases = vec![];
    let mut p = params();
    p.path = vec![[0.; 3]; 514];
    cases.push(p);
    let mut p = params();
    p.stations = vec![p.stations[0].clone(); 33];
    cases.push(p);
    let mut p = params();
    p.stations[1].section.pop();
    cases.push(p);
    let mut p = params();
    p.stations[1].distance = 0.;
    cases.push(p);
    let mut p = params();
    p.stations[1].distance = 4.;
    cases.push(p);
    let mut p = params();
    p.stations[1].rotation_degrees = 3601.;
    cases.push(p);
    let mut p = params();
    p.initial_up = [0., 1., 0.];
    cases.push(p);
    let mut p = params();
    p.stations[0].section[0][0] = f64::NAN;
    cases.push(p);
    let mut p = params();
    p.stations[1].section[0] = p.stations[1].section[1];
    cases.push(p);
    let mut p = params();
    for s in &mut p.stations {
        s.section = vec![[0., 1e-46], [1., 1e-46]];
    }
    cases.push(p);
    let mut p = params();
    p.path[1][1] = 1e9;
    p.stations[1].distance = 1e9;
    cases.push(p);
    let mut p = params();
    p.stations[1].rotation_degrees = 180.;
    cases.push(p);
    for p in cases {
        assert!(build(p).is_err());
    }
}
#[test]
fn outgoing_knot_frame_final_incoming_and_twist() {
    let mut p = params();
    p.path = vec![[0., 0., 0.], [0., 3., 0.], [3., 3., 0.]];
    p.stations[0].distance = 3.;
    p.stations[1].distance = 6.;
    for s in &mut p.stations {
        s.section = vec![[0., 0.], [1., 0.]];
        s.rotation_degrees = 30.;
    }
    let out = build(p).unwrap();
    let m = evaluate_reference(&out).unwrap();
    let a = m.vertices[&out.vertex_roles["start"][1]];
    let b = m.vertices[&out.vertex_roles["end"][1]];
    assert!((f64::from(a[1]) - (3. + 3_f64.sqrt() / 2.)).abs() < 1e-6);
    assert!((a[2] - 0.5).abs() < 1e-6);
    assert_eq!(b[0], 3.);
    assert_eq!(a[1], b[1]);
}

#[test]
fn source_preservation_and_resource_capacity() {
    let first = build(params()).unwrap();
    let mut source = evaluate_reference(&first).unwrap();
    let edge = *source.edges.keys().next().unwrap();
    source.edges.get_mut(&edge).unwrap().seam = true;
    source.edges.get_mut(&edge).unwrap().crease = 0.7;
    let face = *source.faces.keys().next().unwrap();
    source.game_attributes.uv1.insert(face, vec![[0.1, 0.2]; 4]);
    source
        .game_attributes
        .colors
        .insert(face, vec![[0.1, 0.2, 0.3, 1.]; 4]);
    let mut p = params();
    for point in &mut p.path {
        point[2] += 5.;
    }
    let out = plan(&source, &Operation::VariableOpenSweep { params: p.clone() }).unwrap();
    let m = evaluate_reference(&out).unwrap();
    for (id, v) in &source.vertices {
        assert_eq!(m.vertices[id], *v);
    }
    for (id, f) in &source.faces {
        assert_eq!(m.faces[id], *f);
    }
    for (id, e) in &source.edges {
        assert_eq!(m.edges[id], *e);
    }
    assert_eq!(m.game_attributes, source.game_attributes);
    let mut crowded = PolyMesh::default();
    for i in 1..=100_000 {
        crowded.vertices.insert(VertexId(i), [i as f32, 0., 0.]);
    }
    assert!(
        plan(
            &crowded,
            &Operation::VariableOpenSweep { params: p.clone() }
        )
        .is_err()
    );
    source.next_id = u64::MAX - 1;
    assert!(plan(&source, &Operation::VariableOpenSweep { params: p }).is_err());
}
