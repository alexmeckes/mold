use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;
fn compare(
    gpu: &GpuModelExecutor,
    ctx: &GpuContext,
    source: &PolyMesh,
    operation: Operation,
) -> PolyMesh {
    let plan = plan(source, &operation).unwrap();
    let expected = evaluate_reference(&plan).unwrap();
    let actual = gpu.execute(ctx, &plan).unwrap();
    assert_eq!(actual.faces, expected.faces);
    assert_eq!(actual.edges, expected.edges);
    assert_eq!(actual.next_id, expected.next_id);
    assert_eq!(
        actual.vertices.keys().collect::<Vec<_>>(),
        expected.vertices.keys().collect::<Vec<_>>()
    );
    for (id, p) in &actual.vertices {
        for k in 0..3 {
            assert!(
                (p[k] - expected.vertices[id][k]).abs() <= 2e-6,
                "{id:?}: {p:?} vs {:?}",
                expected.vertices[id]
            );
        }
    }
    validate(&actual).unwrap();
    actual
}
#[test]
fn real_gpu_polygon_operations_match_independent_reference_and_attributes() {
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    for p in [
        Primitive::Plane { size: [2., 3.] },
        Primitive::Box { size: [2.; 3] },
        Primitive::Cylinder {
            radius: 1.,
            height: 3.,
            segments: 8,
        },
    ] {
        compare(&gpu, &ctx, &PolyMesh::default(), Operation::Primitive(p));
    }
    let mut cube = compare(
        &gpu,
        &ctx,
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [2.; 3] }),
    );
    let top = *cube
        .faces
        .iter()
        .find(|(_, f)| f.vertices.iter().all(|v| cube.vertices[v][2] == 1.))
        .unwrap()
        .0;
    cube.faces.get_mut(&top).unwrap().material = 7;
    for edge in cube.edges.values_mut() {
        if edge.vertices.iter().all(|v| cube.vertices[v][2] == 1.) {
            edge.seam = true;
            edge.crease = 0.75;
        }
    }
    // Bridge two disconnected, oppositely oriented boundary polygons.
    let bottom = *cube
        .faces
        .iter()
        .find(|(_, f)| f.vertices.iter().all(|v| cube.vertices[v][2] == -1.))
        .unwrap()
        .0;
    let open = compare(
        &gpu,
        &ctx,
        &cube,
        Operation::DeleteFaces {
            faces: cube
                .faces
                .keys()
                .copied()
                .filter(|id| *id != top && *id != bottom)
                .collect(),
        },
    );
    let second = open.faces[&top].vertices.clone();
    let first = second
        .iter()
        .map(|v| {
            *open.faces[&bottom]
                .vertices
                .iter()
                .find(|id| open.vertices[id][0..2] == open.vertices[v][0..2])
                .unwrap()
        })
        .collect();
    let bridged = compare(
        &gpu,
        &ctx,
        &open,
        Operation::Bridge {
            first,
            second,
            material: 9,
        },
    );
    assert_eq!(
        bridged.faces.values().filter(|f| f.material == 9).count(),
        4
    );
    let before = cube.clone();
    let extrusion = plan(
        &cube,
        &Operation::Extrude {
            faces: vec![top],
            offset: [0., 0., 1.],
        },
    )
    .unwrap();
    let candidate = gpu.evaluate(&ctx, &extrusion).unwrap();
    assert_eq!(candidate.stats().compact_caps, 1);
    assert_eq!(candidate.stats().compact_sides, 4);
    let extruded = candidate.finish(&ctx).unwrap();
    assert_eq!(extruded.mesh(), &evaluate_reference(&extrusion).unwrap());
    assert_eq!(cube, before);
    let inset = compare(
        &gpu,
        &ctx,
        extruded.mesh(),
        Operation::Inset {
            face: top,
            distance: 0.25,
        },
    );
    assert_eq!(inset.faces[&top].material, 7);
    let plane = compare(
        &gpu,
        &ctx,
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Plane { size: [2., 2.] }),
    );
    let face = *plane.faces.keys().next().unwrap();
    let ring = plane.faces[&face].vertices.clone();
    let split = compare(
        &gpu,
        &ctx,
        &plane,
        Operation::FaceSplit {
            face,
            a: ring[0],
            b: ring[2],
        },
    );
    let diagonal = *split
        .edges
        .iter()
        .find(|(_, e)| e.vertices.contains(&ring[0]) && e.vertices.contains(&ring[2]))
        .unwrap()
        .0;
    compare(&gpu, &ctx, &split, Operation::EdgeFlip { edge: diagonal });
    compare(
        &gpu,
        &ctx,
        &split,
        Operation::Transform {
            vertices: split.vertices.keys().copied().collect(),
            matrix: [[2., 0., 0.], [0., 2., 0.], [0., 0., 2.]],
            offset: [0., 0., 1.],
        },
    );
    let boundary = *split
        .edges
        .iter()
        .find(|(_, e)| e.vertices.contains(&ring[0]) && e.vertices.contains(&ring[1]))
        .unwrap()
        .0;
    compare(
        &gpu,
        &ctx,
        &split,
        Operation::EdgeCollapse { edge: boundary },
    );
    let deleted = compare(
        &gpu,
        &ctx,
        &split,
        Operation::DeleteFaces {
            faces: split.faces.keys().copied().collect(),
        },
    );
    assert!(deleted.faces.is_empty());
    assert!(deleted.vertices.is_empty());
}
#[test]
fn validated_resident_snapshots_chain_without_four_step_bound_and_reject_bad_plans() {
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let primitive = plan(
        &PolyMesh::default(),
        &Operation::Primitive(Primitive::Plane { size: [2., 2.] }),
    )
    .unwrap();
    let mut snapshot = gpu
        .evaluate(&ctx, &primitive)
        .unwrap()
        .finish(&ctx)
        .unwrap();
    for step in 0..7 {
        let next = plan(
            snapshot.mesh(),
            &Operation::Transform {
                vertices: snapshot.mesh().vertices.keys().copied().collect(),
                matrix: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
                offset: [0., 0., 0.25],
            },
        )
        .unwrap();
        let expected = evaluate_reference(&next).unwrap();
        let candidate = gpu.evaluate_from_snapshot(&ctx, &snapshot, &next).unwrap();
        assert!(candidate.stats().reused_resident_source);
        snapshot = candidate.finish(&ctx).unwrap();
        assert_eq!(snapshot.mesh(), &expected);
        assert!(
            snapshot
                .mesh()
                .vertices
                .values()
                .all(|p| p[2] == (step + 1) as f32 * 0.25)
        );
    }
    let next = plan(
        snapshot.mesh(),
        &Operation::Transform {
            vertices: snapshot.mesh().vertices.keys().copied().collect(),
            matrix: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            offset: [0., 0., 0.25],
        },
    )
    .unwrap();
    let mut malformed = next.clone();
    malformed.positions[0].terms[0].source = VertexId(u64::MAX);
    assert!(gpu.evaluate(&ctx, &malformed).is_err());
    let mut malformed = next.clone();
    malformed.positions[0].vertex = malformed.positions[1].vertex;
    assert!(gpu.evaluate(&ctx, &malformed).is_err());
    let mut malformed = next.clone();
    malformed.source.vertices.values_mut().next().unwrap()[0] += 0.25;
    assert!(
        gpu.evaluate_from_snapshot(&ctx, &snapshot, &malformed)
            .is_err()
    );
    let other = GpuContext::new().unwrap();
    assert!(gpu.evaluate(&other, &next).is_err());
    assert!(gpu.evaluate(&ctx, &next).unwrap().finish(&other).is_err());
    // A finite but overflowing GPU construction is rejected before any publication.
    let mut overflow = next;
    for p in &mut overflow.positions {
        p.offset = [f32::MAX; 3];
        p.matrix = [[f32::MAX; 3]; 3];
    }
    assert!(gpu.evaluate(&ctx, &overflow).unwrap().finish(&ctx).is_err());
}

#[test]
fn actual_gpu_intersection_validation_preserves_structured_diagnostics() {
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let cube_plan = plan(
        &PolyMesh::default(),
        &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
    )
    .unwrap();
    let cube = evaluate_reference(&cube_plan).unwrap();
    let top = *cube
        .faces
        .iter()
        .find(|(_, f)| f.vertices.iter().all(|v| cube.vertices[v][2] == 1.))
        .unwrap()
        .0;
    let mut extrusion = plan(
        &cube,
        &Operation::Extrude {
            faces: vec![top],
            offset: [0., 0., 1.],
        },
    )
    .unwrap();
    // The logical topology remains the approved upward extrusion. Only GPU
    // construction instructions are forged to intersect existing box walls;
    // the actual decoded geometry, not a CPU-executed mesh, must be rejected.
    for recipe in &mut extrusion.positions {
        if !cube.vertices.contains_key(&recipe.vertex) {
            recipe.offset = [0., 0., -1.];
        }
    }
    let error = match gpu.evaluate(&ctx, &extrusion).unwrap().finish(&ctx) {
        Ok(_) => panic!("intersecting GPU construction was published"),
        Err(error) => error,
    };
    match error {
        mesh_gpu::GpuError::Model(ModelError::Intersection {
            diagnostics,
            candidate_next_id,
        }) => {
            assert!(!diagnostics.is_empty());
            assert_eq!(candidate_next_id, extrusion.topology.next_id);
            assert!(
                diagnostics
                    .iter()
                    .flat_map(|d| d.faces)
                    .all(|f| extrusion.topology.faces.contains_key(&f))
            );
        }
        other => panic!("structured GPU intersection was lost: {other}"),
    }
}
