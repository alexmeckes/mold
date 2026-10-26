use mesh_model::{
    inset_surface_region::{Params, Ring},
    *,
};

const MIXED: &str =
    "v 0 0 0\nv 1 0 0\nv 2 0 0\nv 0 1 0\nv 1 1 0\nv 2 1 0\nf 1 2 5\nf 1 5 4\nf 2 3 6 5\n";

fn fixture(text: &str) -> PolyMesh {
    let mut mesh = obj::import_obj(text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for (&id, face) in &mut mesh.faces {
        if face.vertices.len() == 4 {
            face.quad_diagonal = Some(QuadDiagonal::OneThree);
        }
        face.material = 7;
        face.shading = FaceShading::Smooth;
        face.corner_uvs = face
            .vertices
            .iter()
            .map(|v| {
                let p = mesh.vertices[v];
                [p[0], p[1]]
            })
            .collect();
        mesh.game_attributes.uv1.insert(
            id,
            face.corner_uvs
                .iter()
                .map(|p| [0.5 * p[0], 0.5 * p[1]])
                .collect(),
        );
        mesh.game_attributes.colors.insert(
            id,
            face.corner_uvs
                .iter()
                .map(|p| [0.25 * p[0], p[1], 0.25, 1.])
                .collect(),
        );
    }
    validate(&mesh).unwrap();
    mesh
}
fn params(depth: f32) -> Params {
    Params {
        rings: vec![Ring { width: 0.1, depth }],
    }
}
fn all(mesh: &PolyMesh) -> Vec<FaceId> {
    mesh.faces.keys().copied().collect()
}
fn inset(source: &PolyMesh, faces: Vec<FaceId>, p: Params) -> Result<OperationPlan, ModelError> {
    plan(source, &Operation::InsetSurfaceRegion { faces, params: p })
}
fn area(mesh: &PolyMesh, faces: &[FaceId]) -> f64 {
    faces
        .iter()
        .map(|id| {
            let face = &mesh.faces[id];
            (0..face.vertices.len())
                .map(|i| {
                    let a = mesh.vertices[&face.vertices[i]];
                    let b = mesh.vertices[&face.vertices[(i + 1) % face.vertices.len()]];
                    (f64::from(a[0]) * f64::from(b[1]) - f64::from(a[1]) * f64::from(b[0])) * 0.5
                })
                .sum::<f64>()
        })
        .sum()
}

#[test]
fn mixed_planar_caps_have_exact_arity_diagonal_fields_and_independent_area() {
    let source = fixture(MIXED);
    let selected = all(&source);
    for depth in [-0.05, 0., 0.05] {
        let planned = inset(&source, selected.clone(), params(depth)).unwrap();
        let output = evaluate_reference(&planned).unwrap();
        let caps = &planned.output_roles["cap"];
        assert_eq!(caps.len(), selected.len());
        assert_eq!(planned.output_roles["band"].len(), 6);
        assert_eq!(planned.edge_roles["inner"].len(), 6);
        assert!((area(&output, caps) - 1.44).abs() < 1e-6);
        for (&old, &new) in selected.iter().zip(caps) {
            assert_eq!(
                source.faces[&old].vertices.len(),
                output.faces[&new].vertices.len()
            );
            assert_eq!(
                source.faces[&old].quad_diagonal,
                output.faces[&new].quad_diagonal
            );
        }
        for id in &planned.output_roles["faces"] {
            let face = &output.faces[id];
            assert_eq!(face.material, 7);
            assert_eq!(face.shading, FaceShading::Smooth);
            assert_eq!(planned.provenance[id], selected);
            for (i, v) in face.vertices.iter().enumerate() {
                let p = output.vertices[v];
                for (k, coordinate) in p.iter().enumerate().take(2) {
                    assert!((face.corner_uvs[i][k] - coordinate).abs() < 1e-6);
                    assert!((output.game_attributes.uv1[id][i][k] - coordinate * 0.5).abs() < 1e-6);
                }
                assert!((output.game_attributes.colors[id][i][0] - p[0] * 0.25).abs() < 1e-6);
                assert!((output.game_attributes.colors[id][i][1] - p[1]).abs() < 1e-6);
            }
        }
        for (&v, &p) in &source.vertices {
            assert_eq!(output.vertices[&v], p);
        }
        for v in &planned.vertex_roles["inner"] {
            let p = output.vertices[v];
            assert!((p[2] - depth).abs() < 1e-7);
            assert!((0.1 - 1e-6..=1.9 + 1e-6).contains(&p[0]));
            assert!((0.1 - 1e-6..=0.9 + 1e-6).contains(&p[1]));
        }
        validate(&output).unwrap();
    }
}

#[test]
fn triangle_only_shell_front_can_inset_then_extrude_its_named_cap() {
    let source = fixture(MIXED);
    let shell = plan(
        &source,
        &Operation::VariableShell {
            faces: all(&source),
            params: variable_shell::VariableShellParams {
                thickness: 0.05,
                placement: variable_shell::ShellPlacement::Inward,
                weights: vec![],
            },
        },
    )
    .unwrap();
    let shelled = evaluate_reference(&shell).unwrap();
    let front = shell.output_roles["front"].clone();
    assert_eq!(front.len(), 4);
    let planned = inset(&shelled, front.clone(), params(0.03)).unwrap();
    let inset_mesh = evaluate_reference(&planned).unwrap();
    let caps = planned.output_roles["cap"].clone();
    assert_eq!(caps.len(), 4);
    assert!(
        caps.iter()
            .all(|id| inset_mesh.faces[id].vertices.len() == 3
                && inset_mesh.faces[id].quad_diagonal.is_none())
    );
    for (&id, face) in &shelled.faces {
        if !front.contains(&id) {
            assert_eq!(inset_mesh.faces[&id], *face);
            assert_eq!(
                inset_mesh.game_attributes.uv1.get(&id),
                shelled.game_attributes.uv1.get(&id)
            );
            assert_eq!(
                inset_mesh.game_attributes.colors.get(&id),
                shelled.game_attributes.colors.get(&id)
            );
        }
    }
    let extruded = plan(
        &inset_mesh,
        &Operation::ExtrudeNormalRegion {
            faces: caps.clone(),
            params: extrude_normal_region::Params {
                distance: 0.1,
                taper: 1.,
                segments: 2,
            },
        },
    )
    .unwrap();
    let edited = evaluate_reference(&extruded).unwrap();
    for id in &caps {
        assert_eq!(edited.faces[id].corner_uvs, inset_mesh.faces[id].corner_uvs);
        assert_eq!(
            edited.game_attributes.uv1[id],
            inset_mesh.game_attributes.uv1[id]
        );
        assert_eq!(
            edited.game_attributes.colors[id],
            inset_mesh.game_attributes.colors[id]
        );
    }
    validate(&edited).unwrap();
}

#[test]
fn curved_mixed_source_keeps_authored_quad_surface_and_unselected_boundary_fields() {
    let mut source = fixture(MIXED);
    // A plane tilted in x on the right meets the left triangle patch at x=1.
    for point in source.vertices.values_mut() {
        if point[0] == 2. {
            point[2] = 0.1;
        }
    }
    validate(&source).unwrap();
    let selected = all(&source);
    let boundary_edge = *source
        .edges
        .iter()
        .find(|(_, e)| e.vertices.iter().all(|v| source.vertices[v][0] == 0.))
        .unwrap()
        .0;
    source.edges.get_mut(&boundary_edge).unwrap().seam = true;
    source.edges.get_mut(&boundary_edge).unwrap().crease = 0.7;
    let planned = inset(&source, selected.clone(), params(0.)).unwrap();
    let output = evaluate_reference(&planned).unwrap();
    assert_eq!(output.edges[&boundary_edge], source.edges[&boundary_edge]);
    for (&old, &new) in selected.iter().zip(&planned.output_roles["cap"]) {
        assert_eq!(
            source.faces[&old].quad_diagonal,
            output.faces[&new].quad_diagonal
        );
    }
    for v in &planned.vertex_roles["inner"] {
        let p = output.vertices[v];
        let expected = if p[0] <= 1. { 0. } else { 0.1 * (p[0] - 1.) };
        assert!((p[2] - expected).abs() < 1e-6);
    }
    validate(&output).unwrap();
}

#[test]
fn mixed_inset_rejects_discontinuous_fields_internal_masks_bad_width_and_precision() {
    let source = fixture(MIXED);
    let ids = all(&source);
    let mut cases = vec![];
    let mut fields = source.clone();
    fields.faces.get_mut(&ids[1]).unwrap().corner_uvs[0] = [99., 99.];
    cases.push(fields);
    let mut colors = source.clone();
    colors.game_attributes.colors.get_mut(&ids[1]).unwrap()[0] = [1.; 4];
    cases.push(colors);
    let mut masks = source.clone();
    masks
        .edges
        .values_mut()
        .find(|e| {
            source
                .faces
                .values()
                .filter(|f| e.vertices.iter().all(|v| f.vertices.contains(v)))
                .count()
                == 2
        })
        .unwrap()
        .seam = true;
    cases.push(masks);
    let mut translated = source.clone();
    for p in translated.vertices.values_mut() {
        p[0] += 1e6;
    }
    cases.push(translated);
    for bad in cases {
        let before = bad.clone();
        assert!(inset(&bad, ids.clone(), params(0.)).is_err());
        assert_eq!(bad, before);
    }
    let before = source.clone();
    for faces in [vec![ids[0]], vec![ids[0], ids[0]]] {
        assert!(inset(&source, faces, params(0.)).is_err());
    }
    for p in [
        Params {
            rings: vec![Ring {
                width: 0.21,
                depth: 0.,
            }],
        },
        params(0.21),
    ] {
        assert!(inset(&source, ids.clone(), p).is_err());
    }
    assert_eq!(source, before);
}

#[test]
fn mixed_inset_rejects_external_contact_without_partial_geometry() {
    let text = format!(
        "{MIXED}v 0.2 0.2 -0.1\nv 1.8 0.2 -0.1\nv 1.8 0.8 -0.1\nv 0.2 0.8 -0.1\nf 7 8 9 10\n"
    );
    let source = fixture(&text);
    let before = source.clone();
    let selected = source
        .faces
        .iter()
        .filter(|(_, f)| f.vertices.iter().all(|v| source.vertices[v][2] == 0.))
        .map(|(&id, _)| id)
        .collect();
    assert!(inset(&source, selected, params(-0.1)).is_err());
    assert_eq!(source, before);
}

#[test]
fn explicit_cap_diagonal_is_authoritative_while_unmarked_quads_keep_legacy_search() {
    let text = "v 0 0 0\nv 1 0 0\nv 2 0 0\nv 0 1 0\nv 1 1 0\nv 2 1 0\nf 1 2 5 4\nf 2 3 6 5\n";
    for diagonal in [
        None,
        Some(QuadDiagonal::ZeroTwo),
        Some(QuadDiagonal::OneThree),
    ] {
        let mut source = fixture(text);
        for face in source.faces.values_mut() {
            face.quad_diagonal = diagonal;
        }
        let planned = inset(&source, all(&source), params(0.)).unwrap();
        let output = evaluate_reference(&planned).unwrap();
        let expected = diagonal.unwrap_or(QuadDiagonal::ZeroTwo);
        // The old implementation always chose ZeroTwo on this planar fixture,
        // even when the source explicitly authored OneThree. Cap diagonals now
        // retain that source definition; unmarked caps keep the old search.
        for id in &planned.output_roles["cap"] {
            assert_eq!(output.faces[id].quad_diagonal, Some(expected));
        }
        for id in &planned.output_roles["band"] {
            assert_eq!(output.faces[id].quad_diagonal, Some(QuadDiagonal::ZeroTwo));
        }
    }
}
