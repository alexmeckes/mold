//! Configured GPU execution for precise finishing; adapter absence is a test failure.
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::precise::{self, PreciseMeshV1};
use mesh_model::*;
use std::collections::{BTreeMap, BTreeSet};
fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|k| a[k] - b[k])
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|k| a[k] * b[k]).sum()
}
fn disk(polygons: &[Vec<VertexId>]) -> (Vec<VertexId>, ()) {
    let mut counts = BTreeMap::new();
    for q in polygons {
        for i in 0..q.len() {
            let a = q[i];
            let b = q[(i + 1) % q.len()];
            let pair = if a < b { [a, b] } else { [b, a] };
            counts.entry(pair).or_insert_with(Vec::new).push((a, b));
        }
    }
    let mut next = counts
        .values()
        .filter(|v| v.len() == 1)
        .map(|v| v[0])
        .collect::<BTreeMap<_, _>>();
    let start = *next.keys().next().unwrap();
    let mut v = start;
    let mut out = vec![];
    loop {
        out.push(v);
        v = next.remove(&v).unwrap();
        if v == start {
            break;
        }
    }
    assert!(next.is_empty());
    (out, ())
}
fn fixture() -> (PreciseMeshV1, Vec<FaceId>, boundary_blending_rows::Params) {
    let mut text = String::new();
    for y in 0..5 {
        for x in 0..5 {
            text.push_str(&format!("v {x} {y} {}\n", 0.01 * (y * y) as f64));
        }
    }
    for y in 0..4 {
        for x in 0..4 {
            let a = y * 5 + x + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 6, a + 5));
        }
    }
    let mut source = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for (&id, f) in &mut source.faces {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        f.material = 9;
        f.shading = FaceShading::Smooth;
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| {
                let p = source.vertices[v];
                [p[0] / 4., p[1] / 4.]
            })
            .collect();
        source.game_attributes.uv1.insert(id, f.corner_uvs.clone());
        source
            .game_attributes
            .colors
            .insert(id, f.vertices.iter().map(|_| [0.2, 0.3, 0.7, 1.]).collect());
    }
    let mut source = PreciseMeshV1::from(&source);
    for p in source.vertices.values_mut() {
        p[0] += 10_000_000.00000003;
        p[2] += 0.00000000000003;
    }
    let faces = source.faces.keys().copied().collect::<Vec<_>>();
    let polygons = faces
        .iter()
        .map(|id| source.faces[id].vertices.clone())
        .collect::<Vec<_>>();
    let (boundary, _) = disk(&polygons);
    // Choose a consecutive two-station row away from the disk corners.
    let interior = source
        .vertices
        .keys()
        .filter(|v| !boundary.contains(v))
        .copied()
        .collect::<BTreeSet<_>>();
    let start = (0..boundary.len())
        .find(|&i| {
            (0..2).all(|j| {
                source
                    .edges
                    .values()
                    .filter(|e| e.vertices.contains(&boundary[(i + j) % boundary.len()]))
                    .flat_map(|e| e.vertices)
                    .filter(|v| interior.contains(v))
                    .collect::<BTreeSet<_>>()
                    .len()
                    == 1
            })
        })
        .unwrap();
    let mut directions = vec![];
    let mut spacing = vec![];
    for j in 0..2 {
        let v = boundary[(start + j) % boundary.len()];
        let w = source
            .edges
            .values()
            .filter(|e| e.vertices.contains(&v))
            .flat_map(|e| e.vertices)
            .find(|v| interior.contains(v))
            .unwrap();
        let d = sub(source.vertices[&w], source.vertices[&v]);
        directions.push(d);
        spacing.push(dot(d, d).sqrt() * 0.95);
    }
    let p = boundary_blending_rows::Params {
        boundary_anchor: source.vertices[&boundary[0]],
        anchor_tolerance: 1e-5,
        rows: vec![boundary_blending_rows::Row {
            start_station: start,
            directions,
            spacing: vec![spacing.clone(), spacing],
            slope_falloff: 0.5,
        }],
        max_displacement: 0.4,
        max_distance: 0.5,
        max_boundary_angle_radians: 0.3,
        allow_sheet_boundary: true,
    };
    (source, faces, p)
}

#[test]
fn actual_gpu_blending_and_constrained_fairing_match_reference_payloads() {
    let ctx = GpuContext::new().unwrap();
    eprintln!("precise finishing actual adapter: {:?}", ctx.adapter_info());
    let executor = GpuModelExecutor::new(&ctx).unwrap();
    let (source, faces, p) = fixture();
    let blend = precise::plan(
        &source,
        &Operation::BoundaryBlendingRows {
            faces: faces.clone(),
            pins: vec![],
            params: Box::new(p),
        },
    )
    .unwrap();
    let expected = precise::execute_reference(&blend).unwrap();
    let (actual, stats) = executor.execute_precise_with_stats(&ctx, &blend).unwrap();
    assert_eq!(
        serde_json::to_vec(&expected).unwrap(),
        serde_json::to_vec(&actual).unwrap()
    );
    assert_eq!(stats.constructed_vertices, blend.positions.len());
    assert_eq!(
        stats.geometry_readback_bytes,
        (blend.positions.len() * 24) as u64
    );
    assert_eq!(actual.faces, source.faces);
    assert_eq!(actual.edges, source.edges);
    assert_eq!(actual.game_attributes, source.game_attributes);
    let params = subdivision_constraint::FairParams {
        constraints: subdivision_constraint::JointFitParams {
            positions: vec![subdivision_constraint::Position {
                sample: subdivision_surface::Sample {
                    face: faces[10],
                    corner: 0,
                    triangle: 0,
                    barycentric: [0.2, 0.3, 0.5],
                },
                target: precise::fairing::evaluate_samples(
                    &actual,
                    &[subdivision_surface::Sample {
                        face: faces[10],
                        corner: 0,
                        triangle: 0,
                        barycentric: [0.2, 0.3, 0.5],
                    }],
                )
                .unwrap()[0],
            }],
            frames: vec![],
            views: vec![],
            max_angle_radians: 0.1,
            solver: subdivision_surface::Params {
                regularization: 0.01,
                iterations: 256,
                tolerance: 1e-5,
                max_displacement: 0.5,
                max_error: 2.,
            },
        },
        bending_weight: 1.,
        min_bending_reduction: 0.,
    };
    let fair = precise::plan(
        &actual,
        &Operation::SubdivisionConstrainedFair {
            faces,
            pins: blend.vertex_roles["controls"].clone(),
            params: Box::new(params),
        },
    )
    .unwrap();
    let expected = precise::execute_reference(&fair).unwrap();
    let (finished, stats) = executor.execute_precise_with_stats(&ctx, &fair).unwrap();
    assert_eq!(
        serde_json::to_vec(&expected).unwrap(),
        serde_json::to_vec(&finished).unwrap()
    );
    assert_eq!(stats.constructed_vertices, fair.positions.len());
    assert_eq!(
        stats.geometry_readback_bytes,
        (fair.positions.len() * 24) as u64
    );
    assert_eq!(finished.faces, source.faces);
    assert_eq!(finished.edges, source.edges);
    assert_eq!(finished.game_attributes, source.game_attributes);
    for v in &blend.vertex_roles["controls"] {
        assert_eq!(finished.vertices[v], actual.vertices[v]);
    }
}

#[test]
fn actual_gpu_exact_noop_rows_preserve_signed_zero_without_dispatch() {
    let ctx = GpuContext::new().unwrap();
    eprintln!("precise no-op actual adapter: {:?}", ctx.adapter_info());
    let executor = GpuModelExecutor::new(&ctx).unwrap();
    let (mut source, faces, mut params) = fixture();
    for point in source.vertices.values_mut() {
        point[2] = 0.;
    }
    source.vertices.values_mut().next().unwrap()[2] = -0.;
    params.boundary_anchor[2] = 0.;
    for direction in &mut params.rows[0].directions {
        direction[2] = 0.;
    }
    params.rows[0].spacing = vec![vec![1.; 2]; 2];
    let plan = precise::plan(
        &source,
        &Operation::BoundaryBlendingRows {
            faces,
            pins: vec![],
            params: Box::new(params),
        },
    )
    .unwrap();
    assert!(plan.positions.is_empty());
    let expected = precise::execute_reference(&plan).unwrap();
    let (actual, stats) = executor.execute_precise_with_stats(&ctx, &plan).unwrap();
    assert_eq!(
        serde_json::to_vec(&source).unwrap(),
        serde_json::to_vec(&actual).unwrap()
    );
    assert_eq!(
        serde_json::to_vec(&expected).unwrap(),
        serde_json::to_vec(&actual).unwrap()
    );
    for (id, point) in &source.vertices {
        assert_eq!(
            point.map(f64::to_bits),
            actual.vertices[id].map(f64::to_bits)
        );
    }
    assert_eq!(stats.constructed_vertices, 0);
    assert_eq!(stats.geometry_readback_bytes, 0);
    assert_eq!(stats.plan_bytes, 0);
    assert_eq!(stats.output_bytes, 0);
    assert_eq!(stats.source_bytes, 0);
    assert_eq!(stats.peak_bytes, 0);
    assert_eq!(stats.constructed_faces, 0);
    assert_eq!(stats.constructed_corners, 0);
    assert_eq!(stats.compact_caps, 0);
    assert_eq!(stats.compact_sides, 0);
    assert_eq!(stats.copied_faces, 0);
    assert!(!stats.reused_resident_source);
    // The no-work branch still passes the executor's publication guards.
    let mut invalid = plan;
    invalid.geometry_checks.clear();
    invalid.audit.as_mut().unwrap().max_motion = 0.;
    assert!(executor.execute_precise_with_stats(&ctx, &invalid).is_err());
}
