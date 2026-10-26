use mesh_model::*;

fn cube() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [4.; 3] }),
        )
        .unwrap(),
    )
    .unwrap()
}

fn isolated_operations(edge: EdgeId) -> Vec<Operation> {
    vec![
        Operation::Bevel { edge, width: 0.25 },
        Operation::BevelEdges {
            edges: vec![edge],
            width: 0.25,
        },
        Operation::ChamferNetwork {
            edges: vec![edge],
            width: 0.25,
        },
        Operation::FilletEdges {
            edges: vec![edge],
            radius: 0.25,
            segments: 4,
        },
    ]
}

// An independent geometric oracle for the axis-aligned source cube. Both
// endpoints must lie within the original segment, not merely on its line.
fn descendant(source: &PolyMesh, old: &PolyEdge, out: &PolyMesh, edge: &PolyEdge) -> bool {
    let a = source.vertices[&old.vertices[0]];
    let b = source.vertices[&old.vertices[1]];
    edge.vertices.iter().all(|v| {
        let p = out.vertices[v];
        (0..3).all(|k| {
            if a[k] == b[k] {
                p[k] == a[k]
            } else {
                (a[k].min(b[k])..=a[k].max(b[k])).contains(&p[k])
            }
        })
    })
}

#[test]
fn rounding_consumes_selected_fractional_crease_and_preserves_all_other_descendants() {
    let mut source = cube();
    // The primitive's per-face unit charts contain implicit discontinuities.
    // Chamfer/fillet already mark those globally as seams. Use one coherent
    // affine chart so this test independently audits authored metadata without
    // that pre-existing chart-discontinuity policy changing untouched flags.
    for face in source.faces.values_mut() {
        face.corner_uvs = face
            .vertices
            .iter()
            .map(|v| {
                let p = source.vertices[v];
                [p[0] + 2. * p[2], p[1] - p[2]]
            })
            .collect();
    }
    for (i, edge) in source.edges.values_mut().enumerate() {
        edge.crease = (i + 1) as f32 / 32.;
        edge.seam = i % 2 == 0;
    }
    let selected = *source.edges.keys().next().unwrap();
    let before = source.clone();
    for operation in isolated_operations(selected) {
        let output = evaluate_reference(&plan(&source, &operation).unwrap()).unwrap();
        validate(&output).unwrap();
        let mut shortened = 0;
        let mut untouched = 0;
        for (&id, old) in &source.edges {
            let children = output
                .edges
                .values()
                .filter(|e| descendant(&source, old, &output, e))
                .collect::<Vec<_>>();
            if id == selected {
                assert!(
                    children.is_empty(),
                    "selected source crease must be consumed"
                );
                continue;
            }
            assert_eq!(
                children.len(),
                1,
                "every unselected source edge has one descendant"
            );
            assert_eq!(children[0].crease.to_bits(), old.crease.to_bits());
            if old.vertices.iter().all(|v| output.vertices.contains_key(v)) {
                untouched += 1;
                assert_eq!(output.edges[&id], *old, "operation {operation:?}");
            } else {
                shortened += 1;
            }
        }
        assert_eq!((shortened, untouched), (4, 7));
        for edge in output.edges.values() {
            if !source
                .edges
                .iter()
                .any(|(&id, old)| id != selected && descendant(&source, old, &output, edge))
            {
                assert_eq!(
                    edge.crease, 0.,
                    "rounding patch must not inherit consumed sharpness"
                );
            }
        }
        assert_eq!(source, before);
    }
}

#[test]
fn complete_network_consumes_all_authored_creases() {
    let mut source = cube();
    for (i, edge) in source.edges.values_mut().enumerate() {
        edge.crease = (i + 1) as f32 / 32.;
    }
    let edges = source.edges.keys().copied().collect::<Vec<_>>();
    let before = source.clone();
    for operation in [
        Operation::BevelEdges {
            edges: edges.clone(),
            width: 0.25,
        },
        Operation::ChamferNetwork {
            edges: edges.clone(),
            width: 0.25,
        },
        Operation::FilletNetwork {
            edges,
            radius: 0.25,
            segments: 4,
        },
    ] {
        let output = evaluate_reference(&plan(&source, &operation).unwrap()).unwrap();
        validate(&output).unwrap();
        assert!(output.edges.values().all(|e| e.crease == 0.));
        assert_eq!(source, before);
    }
}

#[test]
fn ambiguous_two_edge_crease_junctions_and_excessive_width_reject_atomically() {
    let source = cube();
    let v = *source.vertices.keys().next().unwrap();
    let star = source
        .edges
        .iter()
        .filter_map(|(&id, e)| e.vertices.contains(&v).then_some(id))
        .collect::<Vec<_>>();
    // Reject selected and unselected incident sharpness independently.
    for crease_edge in [star[0], star[2]] {
        let mut marked = source.clone();
        marked.edges.get_mut(&crease_edge).unwrap().crease = 0.375;
        let before = marked.clone();
        for operation in [
            Operation::BevelEdges {
                edges: star[..2].to_vec(),
                width: 0.25,
            },
            Operation::ChamferNetwork {
                edges: star[..2].to_vec(),
                width: 0.25,
            },
            Operation::FilletEdges {
                edges: star[..2].to_vec(),
                radius: 0.25,
                segments: 4,
            },
        ] {
            let error = plan(&marked, &operation).unwrap_err().to_string();
            assert!(error.contains("crease"), "{error}");
            assert_eq!(marked, before);
        }
        for operation in [
            Operation::Bevel {
                edge: star[0],
                width: 2.,
            },
            Operation::FilletEdges {
                edges: vec![star[0]],
                radius: 2.,
                segments: 4,
            },
        ] {
            assert!(plan(&marked, &operation).is_err());
            assert_eq!(marked, before);
        }
    }
}
