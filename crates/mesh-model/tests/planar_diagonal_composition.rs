use mesh_model::*;

fn eval(source: &PolyMesh, op: Operation) -> (OperationPlan, PolyMesh) {
    let p = plan(source, &op).unwrap();
    let out = evaluate_reference(&p).unwrap();
    validate(&out).unwrap();
    (p, out)
}

#[test]
fn planar_shell_caps_preserve_authored_diagonals_through_inset_and_extrude() {
    for diagonal in [QuadDiagonal::ZeroTwo, QuadDiagonal::OneThree] {
        let (_, mut plane) = eval(
            &PolyMesh::default(),
            Operation::Primitive(Primitive::Plane { size: [4., 4.] }),
        );
        let face = *plane.faces.keys().next().unwrap();
        plane.faces.get_mut(&face).unwrap().quad_diagonal = Some(diagonal);
        let (shell, mut source) = eval(
            &plane,
            Operation::QuadShell {
                faces: vec![face],
                params: quad_shell::QuadShellParams {
                    thickness: 0.25,
                    placement: variable_shell::ShellPlacement::Inward,
                    weights: vec![],
                },
            },
        );
        let cap = shell.output_roles["front"][0];
        // The shell's actual stored diagonal, not its triangulation default,
        // must survive every subsequent cap replacement.
        let expected = source.faces[&cap].quad_diagonal;
        assert!(expected.is_some());
        for op in [
            Operation::Inset {
                face: cap,
                distance: 0.5,
            },
            Operation::Extrude {
                faces: vec![cap],
                offset: [0., 0., 0.5],
            },
            Operation::Inset {
                face: cap,
                distance: 0.25,
            },
        ] {
            let old = source.clone();
            let (p, out) = eval(&source, op);
            assert_eq!(source, old);
            assert_eq!(p.output_roles["cap"], vec![cap]);
            assert_eq!(out.faces[&cap].quad_diagonal, expected);
            for (&id, face) in &old.faces {
                if id != cap {
                    assert_eq!(out.faces[&id], *face);
                }
            }
            source = out;
        }
        let points: Vec<_> = source.faces[&cap]
            .vertices
            .iter()
            .map(|v| source.vertices[v])
            .collect();
        assert!(
            points
                .iter()
                .all(|p| p[0].abs() == 1.25 && p[1].abs() == 1.25 && p[2] == 0.5)
        );
    }
}

#[test]
fn warped_explicit_quads_still_reject_ordinary_inset_and_extrude() {
    let (_, mut source) = eval(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Plane { size: [4., 4.] }),
    );
    let face = *source.faces.keys().next().unwrap();
    let vertex = source.faces[&face].vertices[0];
    source.vertices.get_mut(&vertex).unwrap()[2] = 0.25;
    source.faces.get_mut(&face).unwrap().quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    validate(&source).unwrap();
    let before = source.clone();
    for op in [
        Operation::Inset {
            face,
            distance: 0.25,
        },
        Operation::Extrude {
            faces: vec![face],
            offset: [0., 0., 0.5],
        },
    ] {
        assert!(
            plan(&source, &op)
                .unwrap_err()
                .to_string()
                .contains("nonplanar polygon")
        );
        assert_eq!(source, before);
    }
}
