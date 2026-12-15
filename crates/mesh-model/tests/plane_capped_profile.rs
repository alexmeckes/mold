use mesh_model::{
    plane_capped_profile::{CapTriangulation, Hole, Params},
    *,
};

// Exact Python-authored cos/sin products from the failed three-spoke handwheel.
// Keep their f64 values: the nearly collinear radial triples are intentional.
fn handwheel() -> Params {
    Params {
        outer: [
            [0.42, 0.0],
            [0.36373066958946426, 0.20999999999999996],
            [0.21000000000000005, 0.3637306695894642],
            [2.5717582782094416e-17, 0.42],
            [-0.2099999999999999, 0.36373066958946426],
            [-0.36373066958946426, 0.20999999999999996],
            [-0.42, 5.143516556418883e-17],
            [-0.3637306695894642, -0.21000000000000005],
            [-0.2100000000000002, -0.3637306695894641],
            [-7.715274834628324e-17, -0.42],
            [0.21000000000000005, -0.3637306695894642],
            [0.3637306695894641, -0.2100000000000002],
        ]
        .to_vec(),
        holes: vec![
            Hole {
                name: "aperture1".into(),
                points: [
                    [0.10392304845413264, 0.05999999999999999],
                    [0.06000000000000001, 0.10392304845413262],
                    [7.347880794884118e-18, 0.12],
                    [-0.05999999999999998, 0.10392304845413264],
                    [-0.15999999999999995, 0.27712812921102037],
                    [1.959434878635765e-17, 0.32],
                    [0.16000000000000003, 0.27712812921102037],
                    [0.27712812921102037, 0.15999999999999998],
                ]
                .to_vec(),
            },
            Hole {
                name: "aperture2".into(),
                points: [
                    [-0.10392304845413264, 0.05999999999999999],
                    [-0.12, 1.4695761589768237e-17],
                    [-0.10392304845413262, -0.06000000000000001],
                    [-0.06000000000000005, -0.1039230484541326],
                    [-0.16000000000000014, -0.2771281292110203],
                    [-0.27712812921102037, -0.16000000000000003],
                    [-0.32, 3.91886975727153e-17],
                    [-0.27712812921102037, 0.15999999999999998],
                ]
                .to_vec(),
            },
            Hole {
                name: "aperture3".into(),
                points: [
                    [-2.2043642384652355e-17, -0.12],
                    [0.06000000000000001, -0.10392304845413262],
                    [0.1039230484541326, -0.06000000000000005],
                    [0.12, 0.0],
                    [0.32, 0.0],
                    [0.2771281292110203, -0.16000000000000014],
                    [0.16000000000000003, -0.27712812921102037],
                    [-5.878304635907295e-17, -0.32],
                ]
                .to_vec(),
            },
        ],
        lower: [0., 0., 0.],
        upper: [0.08, 0., 0.],
        coordinate_bound: 1.,
        max_rounding_error: 1e-6,
        material: 7,
        cap_triangulation: CapTriangulation::default(),
    }
}

#[test]
fn handwheel_caps_preserve_authored_and_represented_orientation() {
    let p = handwheel();
    let lowered = p.lower().unwrap();
    // No repair, vertex insertion or source-coordinate change.
    let source = p
        .outer
        .iter()
        .chain(p.holes.iter().flat_map(|h| &h.points))
        .collect::<Vec<_>>();
    for (i, xy) in source.iter().enumerate() {
        assert_eq!(lowered.positions[i], [xy[0], xy[1], 0.]);
        assert_eq!(lowered.positions[i + source.len()], [xy[0], xy[1], 0.08]);
    }
    assert_eq!(lowered.face_groups["top"].len(), 40);
    assert_eq!(lowered.face_groups["walls"].len(), 36);
    let plan = plan(
        &PolyMesh::default(),
        &Operation::IndexedSurface {
            params: Box::new(lowered),
        },
    )
    .unwrap();
    let mesh = evaluate_reference(&plan).unwrap();
    validate(&mesh).unwrap();
    assert_eq!(mesh.vertices.len(), 72);
    assert!(mesh.faces.values().all(|f| f.material == 7));
    let triangles = triangulate(&mesh).unwrap();
    assert_eq!(triangles.triangle_faces.len(), 152);
    let volume = triangles
        .mesh
        .triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| triangles.mesh.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum::<f64>();
    // Dodecagon area = 3r²; three 90° apertures contain 9 half-angle trapezoids.
    let expected = (3. * 0.42_f64.powi(2) - 2.25 * (0.32_f64.powi(2) - 0.12_f64.powi(2))) * 0.08;
    assert!((volume - expected).abs() < 1e-8, "{volume} vs {expected}");
}

#[test]
fn dual_domain_ear_selection_keeps_precision_and_winding_rejections() {
    for policy in [
        CapTriangulation::LegacyFirstEar,
        CapTriangulation::QualityEarsV1,
    ] {
        let mut p = handwheel();
        p.cap_triangulation = policy;
        p.outer.reverse();
        assert!(p.lower().is_err());
        let mut p = handwheel();
        p.cap_triangulation = policy;
        p.holes[0].points.reverse();
        assert!(p.lower().is_err());
        let mut p = handwheel();
        p.cap_triangulation = policy;
        p.max_rounding_error = 0.;
        assert!(p.lower().is_err());
        let mut p = handwheel();
        p.cap_triangulation = policy;
        p.holes.clear();
        p.outer = vec![[0., 0.], [1., 1.], [2., 2. + 1e-10]];
        p.coordinate_bound = 3.;
        // Authored area is positive, but every represented point is collinear.
        // Another ear cannot recover precision that the represented mesh lacks.
        assert!(p.lower().is_err());
    }
}

#[test]
fn legacy_policy_keeps_wire_form_and_handwheel_cap_indices() {
    let p = handwheel();
    let value = serde_json::to_value(&p).unwrap();
    assert!(value.get("cap_triangulation").is_none());
    let omitted: Params = serde_json::from_value(value.clone()).unwrap();
    let mut explicit = value;
    explicit["cap_triangulation"] = serde_json::json!("legacy_first_ear");
    let explicit: Params = serde_json::from_value(explicit).unwrap();
    let legacy = p.lower().unwrap();
    assert_eq!(legacy, omitted.lower().unwrap());
    assert_eq!(legacy, explicit.lower().unwrap());
    // Retain the original two cap triangles even though they are ill-conditioned.
    assert_eq!(legacy.faces[38], vec![22, 19, 1]);
    assert_eq!(legacy.faces[39], vec![37, 55, 58]);
    assert_eq!(legacy, p.lower().unwrap());
}

fn evaluate(p: &Params) -> PolyMesh {
    let lowered = p.lower().unwrap();
    let plan = plan(
        &PolyMesh::default(),
        &Operation::IndexedSurface {
            params: Box::new(lowered),
        },
    )
    .unwrap();
    let mesh = evaluate_reference(&plan).unwrap();
    validate(&mesh).unwrap();
    mesh
}

#[test]
fn quality_ears_improve_handwheel_without_changing_sources_or_boundaries() {
    let legacy = handwheel();
    let mut quality = legacy.clone();
    quality.cap_triangulation = CapTriangulation::QualityEarsV1;
    let old = legacy.lower().unwrap();
    let new = quality.lower().unwrap();
    assert_eq!(new.positions, old.positions);
    assert_eq!(new.vertex_groups, old.vertex_groups);
    assert_eq!(new.face_groups, old.face_groups);
    assert_eq!(new.faces.len(), old.faces.len());
    assert_eq!(&new.faces[80..], &old.faces[80..]);
    assert_eq!(new, quality.lower().unwrap());
    let roundtrip: Params =
        serde_json::from_value(serde_json::to_value(&quality).unwrap()).unwrap();
    assert_eq!(roundtrip, quality);
    let old_mesh = evaluate(&legacy);
    let new_mesh = evaluate(&quality);
    assert!(new_mesh.faces.values().all(|face| face.material == 7));
    let old_report = quality::inspect(&old_mesh, None, &Default::default()).unwrap();
    let new_report = quality::inspect(&new_mesh, None, &Default::default()).unwrap();
    let old_shape = old_report.triangle_shape.unwrap().min;
    let new_shape = new_report.triangle_shape.unwrap().min;
    assert!(old_shape < 4e-9, "{old_shape}");
    assert!(new_shape > 0.12, "{new_shape}");
    assert!(new_report.triangle_minimum_angle_degrees.unwrap().min > 3.);
    // Independent expected closed-solid volume still applies after retriangulation.
    let triangulation = triangulate(&new_mesh).unwrap();
    let volume = triangulation
        .mesh
        .triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| triangulation.mesh.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum::<f64>();
    let expected = (3. * 0.42_f64.powi(2) - 2.25 * (0.32_f64.powi(2) - 0.12_f64.powi(2))) * 0.08;
    assert!((volume - expected).abs() < 1e-8);
    eprintln!(
        "handwheel represented minimum shape: legacy={old_shape:.17e}, quality={new_shape:.17e}"
    );
}

#[test]
fn quality_ranking_uses_both_final_cap_planes_and_keeps_first_equal_score() {
    let mut p = handwheel();
    p.outer = vec![[0., 0.], [8., 0.], [2., 7.], [0., 8.]];
    p.holes.clear();
    p.lower = [0.; 3];
    p.upper = [100., 0., 0.];
    p.coordinate_bound = 1000.;
    p.cap_triangulation = CapTriangulation::QualityEarsV1;
    // In XY the best ear is [0,1,2]. A steep cap changes the best ear to [3,0,1].
    assert_eq!(p.lower().unwrap().faces[1], vec![4, 5, 6]);
    p.upper = [100., 8., 8.];
    assert_eq!(p.lower().unwrap().faces[1], vec![7, 4, 5]);
    evaluate(&p);
    p.lower = [-100., 8., 8.];
    p.upper = [0.; 3];
    assert_eq!(p.lower().unwrap().faces[1], vec![7, 4, 5]);
    evaluate(&p);
    p.outer = vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
    p.lower = [0.; 3];
    p.upper = [1., 0., 0.];
    assert_eq!(p.lower().unwrap().faces[1], vec![7, 4, 5]);
}
