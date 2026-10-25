use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;

fn row_fixture() -> (
    PolyMesh,
    Vec<FaceId>,
    Vec<VertexId>,
    boundary_row_control::Params,
) {
    let mut obj = String::new();
    for y in 0..7 {
        for x in 0..7 {
            obj.push_str(&format!("v {x} {y} {}\n", 0.01 * (y * y) as f64));
        }
    }
    for y in 0..6 {
        for x in 0..6 {
            let a = y * 7 + x + 1;
            obj.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 8, a + 7));
        }
    }
    let mut mesh = obj::import_obj(&obj, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for (&id, face) in &mut mesh.faces {
        face.material = 3;
        face.shading = FaceShading::Smooth;
        face.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        face.corner_uvs = face
            .vertices
            .iter()
            .map(|v| {
                let p = mesh.vertices[v];
                [p[0] / 6., p[1] / 6.]
            })
            .collect();
        mesh.game_attributes.uv1.insert(id, face.corner_uvs.clone());
        mesh.game_attributes.colors.insert(
            id,
            face.vertices
                .iter()
                .map(|v| {
                    let p = mesh.vertices[v];
                    [p[0] / 6., p[1] / 6., 0.25, 1.]
                })
                .collect(),
        );
    }
    let faces = mesh
        .faces
        .iter()
        .filter(|(_, f)| {
            f.vertices.iter().all(|v| {
                let p = mesh.vertices[v];
                p[0] >= 1. && p[0] <= 5. && p[1] >= 1. && p[1] <= 5.
            })
        })
        .map(|(&id, _)| id)
        .collect();
    let pin = mesh
        .vertices
        .iter()
        .find(|(_, p)| p[0] == 3. && p[1] == 3.)
        .map(|(&id, _)| id)
        .unwrap();
    let row = |start_station, dy: f64, dz: f64| boundary_row_control::Row {
        start_station,
        directions: vec![[0., dy, dz]; 3],
        spacing: vec![(dy * dy + dz * dz).sqrt() * 0.97; 3],
    };
    let params = boundary_row_control::Params {
        boundary_anchor: [1., 1., 0.01],
        anchor_tolerance: 1e-5,
        rows: vec![row(1, 1., 0.03), row(9, -1., -0.09)],
        max_displacement: 0.1,
        max_distance: 0.2,
        max_boundary_angle_radians: 0.3,
        allow_sheet_boundary: false,
    };
    (mesh, faces, vec![pin], params)
}

#[test]
fn actual_gpu_connected_boundary_rows_preserve_fields_and_match_reference() {
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    eprintln!(
        "full profile rows adapter: {:?}; executor: {}",
        ctx.adapter_info(),
        gpu.backend_name()
    );
    let (source, faces, pins, params) = row_fixture();
    let plan = boundary_row_control::build(&source, &faces, &pins, &params).unwrap();
    let expected = evaluate_reference(&plan).unwrap();
    let output = gpu.evaluate(&ctx, &plan).unwrap().finish(&ctx).unwrap();
    let actual = output.mesh();
    assert_eq!(actual, &expected);
    validate(actual).unwrap();
    assert_eq!(actual.faces, source.faces);
    assert_eq!(actual.edges, source.edges);
    assert_eq!(actual.game_attributes, source.game_attributes);
    assert_eq!(plan.vertex_roles["controls"].len(), 6);
    for (&v, point) in &source.vertices {
        if !plan.vertex_roles["controls"].contains(&v) {
            assert_eq!(actual.vertices[&v], *point);
        }
    }
    for (index, row) in params.rows.iter().enumerate() {
        for (offset, v) in plan.vertex_roles[&format!("row_{index}")]
            .iter()
            .enumerate()
        {
            let b = plan.vertex_roles["boundary"][(row.start_station + offset) % 16];
            let delta: [f64; 3] = std::array::from_fn(|k| {
                f64::from(actual.vertices[v][k]) - f64::from(source.vertices[&b][k])
            });
            let length = delta.iter().map(|x| x * x).sum::<f64>().sqrt();
            assert!((length - row.spacing[offset]).abs() < 1e-6);
            let direction = row.directions[offset];
            let direction_length = direction.iter().map(|x| x * x).sum::<f64>().sqrt();
            for k in 0..3 {
                assert!((delta[k] / length - direction[k] / direction_length).abs() < 1e-6);
            }
        }
    }
}

#[test]
fn actual_gpu_full_profile_junction_preserves_complete_boundary_and_matches_reference() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../mesh-model/tests/fixtures/profile-junction.json"
    ))
    .unwrap();
    let mut source: PolyMesh = serde_json::from_value(fixture["source"].clone()).unwrap();
    let faces: Vec<FaceId> = serde_json::from_value(fixture["faces"].clone()).unwrap();
    let params: profile_junction_patch::Params =
        serde_json::from_value(fixture["params"].clone()).unwrap();
    // Exercise a second complete UV channel in addition to retained fixture colors.
    for (&id, face) in &source.faces {
        source
            .game_attributes
            .uv1
            .insert(id, face.corner_uvs.clone());
    }
    assert_eq!(source.faces.len(), 217);
    assert_eq!(faces.len(), 170);
    assert_eq!(params.position_guides.len(), 15);
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    eprintln!(
        "full profile junction adapter: {:?}; executor: {}",
        ctx.adapter_info(),
        gpu.backend_name()
    );
    let plan = profile_junction_patch::build(&source, &faces, &params).unwrap();
    let expected = evaluate_reference(&plan).unwrap();
    let output = gpu.evaluate(&ctx, &plan).unwrap().finish(&ctx).unwrap();
    let actual = output.mesh();
    assert_eq!(actual, &expected);
    validate(actual).unwrap();
    assert_eq!(actual.faces.len(), source.faces.len());
    assert_eq!(plan.output_roles["patch"].len(), 170);
    assert_eq!(plan.output_roles["core"].len(), 30);
    let center = plan.vertex_roles["junction_center"][0];
    assert_eq!(
        actual
            .edges
            .values()
            .filter(|edge| edge.vertices.contains(&center))
            .count(),
        5
    );
    let old_center = source
        .vertices
        .iter()
        .find(|(_, p)| p.map(f64::from) == params.center_anchor)
        .map(|(&id, _)| id)
        .unwrap();
    assert_eq!(
        source
            .edges
            .values()
            .filter(|edge| edge.vertices.contains(&old_center))
            .count(),
        10
    );
    let boundary = &plan.vertex_roles["boundary"];
    for &v in boundary {
        assert_eq!(actual.vertices[&v], source.vertices[&v]);
    }
    for i in 0..boundary.len() {
        let a = boundary[i];
        let b = boundary[(i + 1) % boundary.len()];
        let (&id, edge) = source
            .edges
            .iter()
            .find(|(_, edge)| edge.vertices.contains(&a) && edge.vertices.contains(&b))
            .unwrap();
        assert_eq!(actual.edges[&id], *edge);
    }
    for index in 0..3 {
        let section = &plan.vertex_roles[&format!("incoming_section_{index}")];
        assert_eq!(section.len(), 23);
        for &v in section {
            assert_eq!(actual.vertices[&v], source.vertices[&v]);
        }
    }
    // Unretired source faces include the whole incoming profile collar and exterior.
    for (&id, face) in &source.faces {
        if let Some(retained) = actual.faces.get(&id) {
            assert_eq!(retained, face);
            assert_eq!(
                actual.game_attributes.uv1[&id],
                source.game_attributes.uv1[&id]
            );
            assert_eq!(
                actual.game_attributes.colors[&id],
                source.game_attributes.colors[&id]
            );
        } else {
            assert!(faces.contains(&id));
        }
    }
    for &id in &plan.output_roles["core"] {
        assert!(actual.game_attributes.uv1.contains_key(&id));
        assert!(actual.game_attributes.colors.contains_key(&id));
    }
}

#[test]
fn actual_gpu_multi_depth_blending_rows_preserve_fields_and_physical_spacing() {
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    eprintln!(
        "multi-depth rows adapter: {:?}; executor: {}",
        ctx.adapter_info(),
        gpu.backend_name()
    );
    let (source, faces, _, old) = row_fixture();
    let params = boundary_blending_rows::Params {
        boundary_anchor: old.boundary_anchor,
        anchor_tolerance: old.anchor_tolerance,
        rows: vec![boundary_blending_rows::Row {
            start_station: old.rows[0].start_station,
            directions: old.rows[0].directions.clone(),
            spacing: vec![old.rows[0].spacing.clone(), vec![0.95; 3]],
            slope_falloff: 0.5,
        }],
        max_displacement: 0.2,
        max_distance: 0.3,
        max_boundary_angle_radians: old.max_boundary_angle_radians,
        allow_sheet_boundary: false,
    };
    let plan = boundary_blending_rows::build(&source, &faces, &[], &params).unwrap();
    let expected = evaluate_reference(&plan).unwrap();
    let output = gpu.evaluate(&ctx, &plan).unwrap().finish(&ctx).unwrap();
    let actual = output.mesh();
    assert_eq!(actual, &expected);
    validate(actual).unwrap();
    assert_eq!(actual.faces, source.faces);
    assert_eq!(actual.edges, source.edges);
    assert_eq!(actual.game_attributes, source.game_attributes);
    assert_eq!(plan.vertex_roles["controls"].len(), 6);
    for (&v, point) in &source.vertices {
        if !plan.vertex_roles["controls"].contains(&v) {
            assert_eq!(actual.vertices[&v], *point);
        }
    }
    for depth in 0..2 {
        for station in 0..3 {
            let control = plan.vertex_roles[&format!("row_0_depth_{depth}")][station];
            let previous = if depth == 0 {
                plan.vertex_roles["boundary"][(params.rows[0].start_station + station) % 16]
            } else {
                plan.vertex_roles["row_0_depth_0"][station]
            };
            let delta: [f64; 3] = std::array::from_fn(|k| {
                f64::from(actual.vertices[&control][k]) - f64::from(actual.vertices[&previous][k])
            });
            assert!(
                (delta.iter().map(|x| x * x).sum::<f64>().sqrt()
                    - params.rows[0].spacing[depth][station])
                    .abs()
                    < 1e-6
            );
        }
    }
}
