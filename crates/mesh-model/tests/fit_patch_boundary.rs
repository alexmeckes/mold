use mesh_model::{loop_shaping::CurveLandmark, *};
fn grid(outside: bool) -> PolyMesh {
    let mut text = String::new();
    for y in -1..=1 {
        for x in -1..=1 {
            text.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    text.push_str("f 1 2 5 4\nf 2 3 6 5\nf 4 5 8 7\nf 5 6 9 8\n");
    if outside {
        text.push_str("v 4 4 0\nv 5 4 0\nv 4 5 0\nf 10 11 12\n");
    }
    let mut m = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for f in m.faces.values_mut().filter(|f| f.vertices.len() == 4) {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    }
    for (&id, f) in &mut m.faces {
        f.material = 7;
        f.shading = FaceShading::Smooth;
        m.game_attributes.uv1.insert(id, f.corner_uvs.clone());
        m.game_attributes
            .colors
            .insert(id, vec![[0.1, 0.2, 0.3, 1.]; f.vertices.len()]);
    }
    for e in m.edges.values_mut() {
        e.crease = 0.3;
        e.seam = true;
    }
    validate(&m).unwrap();
    m
}
fn op(m: &PolyMesh, delta: [f32; 3]) -> Operation {
    let source = [
        [-1., -1., 0.],
        [0., -1., 0.],
        [1., -1., 0.],
        [1., 0., 0.],
        [1., 1., 0.],
        [0., 1., 0.],
        [-1., 1., 0.],
        [-1., 0., 0.],
    ];
    Operation::FitPatchBoundary {
        faces: m
            .faces
            .iter()
            .filter_map(|(&id, f)| (f.vertices.len() == 4).then_some(id))
            .collect(),
        points: source
            .map(|p| std::array::from_fn(|k| p[k] + delta[k]))
            .to_vec(),
        landmarks: source
            .iter()
            .enumerate()
            .map(|(i, &source)| CurveLandmark {
                source,
                point_index: i as u32,
                pinned: false,
            })
            .collect(),
        pins: vec![],
        strength: 1.,
        params: arap_deform::Params {
            iterations: 128,
            tolerance: 1e-4,
        },
    }
}
#[test]
fn rigid_contour_moves_free_interior_preserves_fields_and_untouched_component() {
    let m = grid(true);
    let mut operation = op(&m, [0.3, 0.1, 3.]);
    if let Operation::FitPatchBoundary {
        points, landmarks, ..
    } = &mut operation
    {
        *points = points.iter().step_by(2).copied().collect();
        *landmarks = landmarks
            .iter()
            .step_by(2)
            .cloned()
            .enumerate()
            .map(|(i, mut l)| {
                l.point_index = i as u32;
                l
            })
            .collect();
    }
    let p = plan(&m, &operation).unwrap();
    let out = evaluate_reference(&p).unwrap();
    let center = *m.vertices.iter().find(|(_, p)| **p == [0.; 3]).unwrap().0;
    for k in 0..3 {
        assert!((out.vertices[&center][k] - [0.3, 0.1, 3.][k]).abs() < 1e-5);
    }
    assert_eq!(p.vertex_roles["interior"], vec![center]);
    assert_eq!(m.faces, out.faces);
    assert_eq!(m.edges, out.edges);
    assert_eq!(m.game_attributes, out.game_attributes);
    assert_eq!(m.next_id, out.next_id);
    for (&v, &pos) in m.vertices.iter().filter(|(_, p)| p[0] >= 4.) {
        assert_eq!(out.vertices[&v], pos);
    }
    for &f in &p.output_roles["faces"] {
        assert_eq!(p.provenance[&f], vec![f]);
    }
    // The final rigid result succeeds even though the boundary-only cage folds.
    let mut boundary_only = m.clone();
    for &v in &p.vertex_roles["boundary"] {
        boundary_only.vertices.insert(v, out.vertices[&v]);
    }
    assert!(validate(&boundary_only).is_err());
}
#[test]
fn exact_pin_and_partial_boundary_strength_with_atomic_bad_inputs() {
    let m = grid(false);
    let before = m.clone();
    let center = *m.vertices.iter().find(|(_, p)| **p == [0.; 3]).unwrap().0;
    let mut operation = op(&m, [0.1, 0., 0.1]);
    if let Operation::FitPatchBoundary { pins, strength, .. } = &mut operation {
        pins.push(center);
        *strength = 0.5;
    }
    let p = plan(&m, &operation).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(out.vertices[&center], [0.; 3]);
    assert_eq!(p.vertex_roles["pins"], vec![center]);
    let lower = *m
        .vertices
        .iter()
        .find(|(_, p)| **p == [-1., -1., 0.])
        .unwrap()
        .0;
    assert_eq!(out.vertices[&lower], [-0.95, -1., 0.05]);
    for case in 0..7 {
        let mut bad = operation.clone();
        if let Operation::FitPatchBoundary {
            faces,
            points,
            landmarks,
            pins,
            params,
            ..
        } = &mut bad
        {
            match case {
                0 => pins.push(center),
                1 => pins.push(lower),
                2 => faces.push(faces[0]),
                3 => {
                    faces.remove(0);
                }
                4 => points[1] = points[0],
                5 => landmarks[1].source = [99.; 3],
                _ => params.iterations = 0,
            }
        }
        assert!(plan(&m, &bad).is_err(), "case {case}");
        assert_eq!(m, before);
    }
}
#[test]
fn no_op_and_all_pinned_constraints_preserve_mesh_exactly() {
    let m = grid(false);
    for pin_mode in 0..3 {
        let mut operation = op(&m, [0.; 3]);
        if let Operation::FitPatchBoundary {
            pins, landmarks, ..
        } = &mut operation
        {
            if pin_mode > 0 {
                for l in landmarks {
                    l.pinned = true;
                }
            }
            if pin_mode == 2 {
                *pins = m.vertices.keys().copied().collect();
            }
        }
        let p = plan(&m, &operation).unwrap();
        assert_eq!(evaluate_reference(&p).unwrap(), m);
        assert!(p.vertex_roles["moved"].is_empty());
        assert_eq!(p.vertex_roles["pins"].len(), [0, 8, 9][pin_mode]);
        // Exact rest constraints still take the complete checked solver path.
        for case in 0..6 {
            let mut invalid = operation.clone();
            if let Operation::FitPatchBoundary {
                params, strength, ..
            } = &mut invalid
            {
                match case {
                    0 => params.iterations = 0,
                    1 => params.iterations = 257,
                    2 => params.tolerance = f32::NAN,
                    3 => params.tolerance = 1e-8,
                    4 => params.tolerance = 0.1,
                    _ => *strength = 0.,
                }
            }
            assert!(
                plan(&m, &invalid).is_err(),
                "pin mode {pin_mode}, case {case}"
            );
        }
    }
}
#[test]
fn neighboring_boundary_owners_deform_but_other_positions_stay_exact() {
    let mut m = grid(false);
    // Inset retires the interior edges; this fixture tests neighboring owners,
    // while the rigid-contour test separately exercises protected attributes.
    for edge in m.edges.values_mut() {
        edge.seam = false;
        edge.crease = 0.;
    }
    // Add a collar through the public inset primitive: its cap is a four-quad disk.
    let inset = Operation::QuadRegionInset {
        faces: m.faces.keys().copied().collect(),
        params: quad_region_inset::Params {
            boundary_anchor: [-1., -1., 0.],
            anchor_tolerance: 0.001,
            rings: vec![vec![
                [-0.75, -0.75, 0.],
                [0., -0.75, 0.],
                [0.75, -0.75, 0.],
                [0.75, 0., 0.],
                [0.75, 0.75, 0.],
                [0., 0.75, 0.],
                [-0.75, 0.75, 0.],
                [-0.75, 0., 0.],
            ]],
        },
    };
    let p = plan(&m, &inset).unwrap();
    m = evaluate_reference(&p).unwrap();
    let cap = p.output_roles["cap"].clone();
    let mut operation = op(&grid(false), [0.1, 0., 0.1]);
    if let Operation::FitPatchBoundary {
        faces,
        points,
        landmarks,
        ..
    } = &mut operation
    {
        *faces = cap.clone();
        for (point, l) in points.iter_mut().zip(landmarks) {
            l.source = l.source.map(|v| v * 0.75);
            *point = std::array::from_fn(|k| l.source[k] + [0.1, 0., 0.1][k]);
        }
    }
    let fit = plan(&m, &operation).unwrap();
    let out = evaluate_reference(&fit).unwrap();
    assert!(fit.output_roles["faces"].len() > cap.len());
    for (&v, &position) in &m.vertices {
        if !fit.vertex_roles["selected"].contains(&v) {
            assert_eq!(out.vertices[&v], position);
        }
    }
    assert_eq!(out.faces, m.faces);
    assert_eq!(out.edges, m.edges);
    validate(&out).unwrap();
}

#[test]
fn small_authored_motion_is_not_canonicalized_as_a_no_op() {
    let m = grid(false);
    let motion = 1e-7;
    let p = plan(&m, &op(&m, [0., 0., motion])).unwrap();
    let out = evaluate_reference(&p).unwrap();
    let center = *m.vertices.iter().find(|(_, p)| **p == [0.; 3]).unwrap().0;
    assert_eq!(out.vertices[&center][2], motion);
    assert!(p.vertex_roles["moved"].contains(&center));
    assert_eq!(p.vertex_roles["moved"].len(), m.vertices.len());
    assert_eq!(out.faces, m.faces);
    assert_eq!(out.edges, m.edges);
    assert_eq!(out.game_attributes, m.game_attributes);
}
