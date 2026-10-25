use super::sections::channel_sample;
use super::*;

fn dimensions() -> Incoming {
    Incoming {
        bands: None,
        boundary_start: 0,
        boundary_count: 9,
        width: 1.6,
        depth: 0.35,
        shoulder_radius: 0.25,
        blend_length: 2.,
    }
}

fn source_fixture(branches: usize) -> (PolyMesh, Vec<FaceId>, Params) {
    source_fixture_spokes(branches, 16)
}
fn source_fixture_spokes(branches: usize, spokes: usize) -> (PolyMesh, Vec<FaceId>, Params) {
    source_fixture_with_bands(branches, spokes, false)
}
fn source_fixture_with_bands(
    branches: usize,
    spokes: usize,
    banded: bool,
) -> (PolyMesh, Vec<FaceId>, Params) {
    let tee = branches == 0;
    let branches = if tee { 3 } else { branches };
    let count = 2 * spokes;
    let mouth_counts = if banded {
        vec![9, 9, 9]
    } else if spokes == 10 {
        vec![5, 5, 5]
    } else if branches == 3 {
        vec![7, 9, 11]
    } else {
        vec![7, 7, 7, 7]
    };
    let angles = if tee {
        vec![-90_f64, 0., 90.]
    } else if branches == 3 {
        vec![-95_f64, 25., 145.]
    } else {
        vec![-90_f64, 0., 90., 180.]
    };
    let mut boundary = vec![];
    let mut incoming = vec![];
    for branch in 0..branches {
        let mut p = dimensions();
        p.boundary_start = boundary.len() as u32;
        p.boundary_count = mouth_counts[branch];
        let a = angles[branch].to_radians();
        // Fixed mouths intentionally differ from interior target dimensions,
        // so blend-length edits control a physical dimensional transition.
        let mut mouth = p.clone();
        mouth.width = 2.;
        mouth.depth = 0.45;
        mouth.shoulder_radius = 0.2;
        let arc = std::f64::consts::FRAC_PI_2 * mouth.shoulder_radius;
        let total = 2. * (arc + mouth.depth - mouth.shoulder_radius) + mouth.width
            - 2. * mouth.shoulder_radius;
        let shoulder = arc / total;
        let wall = (arc + mouth.depth - mouth.shoulder_radius) / total;
        let mut stations = vec![0., shoulder, wall, 0.5, 1. - wall, 1. - shoulder, 1.];
        if mouth_counts[branch] >= 9 {
            stations.extend([shoulder * 0.5, 1. - shoulder * 0.5]);
        }
        if mouth_counts[branch] >= 11 {
            stations.extend([(wall + 0.5) * 0.5, 1. - (wall + 0.5) * 0.5]);
        }
        // Four-way fixtures use the same physically explicit minimum row count.
        if mouth_counts[branch] == 5 {
            stations = vec![0., wall, 0.5, 1. - wall, 1.];
        }
        stations.sort_by(f64::total_cmp);
        let profile = if banded {
            p.bands = Some(PhysicalBands {
                spans: [
                    [0, 1],
                    [1, 2],
                    [2, 3],
                    [3, 3],
                    [3, 5],
                    [5, 5],
                    [5, 6],
                    [6, 7],
                    [7, 8],
                ],
            });
            vec![
                [-1.5, 0.],
                [-1.25, 0.],
                [-1., 0.],
                [-0.6, -0.45],
                [0., -0.45],
                [0.6, -0.45],
                [1., 0.],
                [1.25, 0.],
                [1.5, 0.],
            ]
        } else {
            stations
                .into_iter()
                .map(|station| channel_sample(station, &mouth))
                .collect()
        };
        for [x, z] in profile {
            let length = if tee { 4. } else { 5. };
            boundary.push([
                length * a.cos() - x * a.sin(),
                length * a.sin() + x * a.cos(),
                z,
            ]);
        }
        incoming.push(p);
        let next = if branch + 1 < branches {
            angles[branch + 1]
        } else {
            angles[0] + 360.
        };
        let extras = if branches == 3 && branch == 2 { 3 } else { 1 };
        for j in 0..extras {
            let t = (j + 1) as f64 / (extras + 1) as f64;
            let theta = (angles[branch] * (1. - t) + next * t).to_radians();
            // The new banded positive control keeps connector radii outside
            // mouth radii, avoiding artificial thin scalloped radial wedges.
            let radius = if banded {
                5.5
            } else if tee {
                4.25
            } else {
                4.5
            };
            boundary.push([radius * theta.cos(), radius * theta.sin(), 0.]);
        }
    }
    assert_eq!(boundary.len(), count);
    let first_angle = boundary[0][1].atan2(boundary[0][0]);
    let mut source = PolyMesh::default();
    let center = add_vertex(&mut source, [0., 0., -0.45]).unwrap();
    let mut rings = vec![];
    for layer in 0..9 {
        let mut ring = vec![];
        for (j, target) in boundary.iter().enumerate() {
            let uniform = first_angle + j as f64 * 2. * std::f64::consts::PI / count as f64;
            let mut angle = target[1].atan2(target[0]);
            while angle < first_angle - 1e-10 {
                angle += 2. * std::f64::consts::PI;
            }
            let t = if layer < 2 {
                0.
            } else {
                ((layer - 1) as f64 / 6.).min(1.)
            };
            let uniform = if tee {
                0.5 * uniform + 0.5 * angle
            } else {
                uniform
            };
            let theta = uniform * (1. - t) + angle * t;
            let r = if layer == 0 {
                1.25 + 0.25 * (j % 2) as f64
            } else {
                2.25 * (1. - t) + target[0].hypot(target[1]) * t
            };
            let r = if layer == 8 { r * 1.1 } else { r };
            let z = -0.45 * (1. - t) + target[2] * t;
            ring.push(
                add_vertex(
                    &mut source,
                    [(r * theta.cos()) as f32, (r * theta.sin()) as f32, z as f32],
                )
                .unwrap(),
            );
        }
        rings.push(ring);
    }
    let mut faces = vec![];
    for j in 0..spokes {
        let id = add_face(
            &mut source,
            vec![
                center,
                rings[0][2 * j],
                rings[0][2 * j + 1],
                rings[0][(2 * j + 2) % count],
            ],
            vec![[0.; 2]; 4],
            3,
        )
        .unwrap();
        faces.push(id);
    }
    for layer in 0..8 {
        for j in 0..count {
            let material = if layer == 7 {
                9
            } else if (4..=6).contains(&layer) && j < 7 {
                77
            } else {
                3
            };
            let id = add_face(
                &mut source,
                vec![
                    rings[layer][j],
                    rings[layer + 1][j],
                    rings[layer + 1][(j + 1) % count],
                    rings[layer][(j + 1) % count],
                ],
                vec![[0.; 2]; 4],
                material,
            )
            .unwrap();
            source.faces.get_mut(&id).unwrap().quad_diagonal = Some(QuadDiagonal::ZeroTwo);
            if layer < 7 {
                faces.push(id);
            }
        }
    }
    if !banded {
        for point in source.vertices.values_mut() {
            point[2] += 0.01 * (point[0] * point[0] + 0.6 * point[1] * point[1]);
        }
    }
    for face in source.faces.values_mut() {
        face.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    }
    rebuild_edges(&mut source).unwrap();
    for id in source.faces.keys().copied().collect::<Vec<_>>() {
        if face_triangles(&source, &source.faces[&id]).is_err() {
            source.faces.get_mut(&id).unwrap().quad_diagonal = Some(QuadDiagonal::OneThree);
            if let Err(error) = face_triangles(&source, &source.faces[&id]) {
                panic!("invalid source face {id:?}: {error}");
            }
        }
    }
    for (&id, face) in &mut source.faces {
        face.corner_uvs = face
            .vertices
            .iter()
            .map(|v| {
                let p = source.vertices[v];
                [0.5 + p[0] / 16., 0.5 + p[1] / 16.]
            })
            .collect();
        source.game_attributes.uv1.insert(
            id,
            face.vertices
                .iter()
                .map(|v| {
                    let p = source.vertices[v];
                    [0.25 + p[0] / 32., 0.25 + p[1] / 32.]
                })
                .collect(),
        );
        source.game_attributes.colors.insert(
            id,
            face.vertices
                .iter()
                .map(|v| {
                    let p = source.vertices[v];
                    [0.5 + p[0] / 32., 0.5 + p[1] / 32., 0.5 + p[2] / 8., 1.]
                })
                .collect(),
        );
    }
    let anchor = source.vertices[&rings[7][0]].map(f64::from);
    let params = Params {
        background: None,
        background_normal: BackgroundNormalPolicy::default(),
        background_mapping: BackgroundMapping::default(),
        boundary_anchor: anchor,
        center_anchor: [0., 0., -0.45],
        radial_anchor: source.vertices[&rings[0][0]].map(f64::from),
        max_motion: 2.,
        iterations: 4096,
        tolerance: 1e-6,
        anchor_tolerance: 1e-5,
        phase: 0,
        max_distance: 2.,
        incoming,
    };
    (source, faces, params)
}

#[test]
fn t_oblique_y_and_x_replace_shared_core_and_shape_full_profile() {
    for branches in [3, 4, 0] {
        let (source, faces, params) = source_fixture(branches);
        validate(&source).unwrap();
        if let Ok(destination) = std::env::var("MESH_DIMENSIONAL_FIXTURE_OUT") {
            let path = std::path::Path::new(&destination).join(format!("junction-{branches}.json"));
            std::fs::write(path,serde_json::to_vec(&serde_json::json!({"source":source,"faces":faces,"params":params,"source_rings":source.vertices.keys().copied().skip(1).collect::<Vec<_>>().chunks(32).collect::<Vec<_>>(),"source_ring_faces":source.faces.keys().copied().skip(16).collect::<Vec<_>>().chunks(32).collect::<Vec<_>>()})).unwrap()).unwrap();
        }
        let plan = build(&source, &faces, &params)
            .unwrap_or_else(|error| panic!("layout {branches}: {error}"));
        let actual = evaluate_reference(&plan).unwrap();
        assert_eq!(actual, plan.topology);
        let expected_core = if branches == 0 { 48 } else { 64 };
        assert_eq!(plan.output_roles["core"].len(), expected_core);
        assert_eq!(
            plan.output_roles["patch"].len(),
            faces.len() + expected_core - 48
        );
        for v in &plan.vertex_roles["boundary"] {
            assert_eq!(source.vertices[v], actual.vertices[v]);
        }
        for (&id, face) in &source.faces {
            if !faces.contains(&id) {
                assert_eq!(*face, actual.faces[&id]);
                assert_eq!(
                    source.game_attributes.uv1.get(&id),
                    actual.game_attributes.uv1.get(&id)
                );
                assert_eq!(
                    source.game_attributes.colors.get(&id),
                    actual.game_attributes.colors.get(&id)
                );
            }
        }
        for id in &plan.output_roles["core"] {
            assert!(actual.game_attributes.uv1.contains_key(id));
            assert!(actual.game_attributes.colors.contains_key(id));
        }
        assert!(plan.vertex_roles["dimension_controls"].iter().any(|v| {
            source
                .vertices
                .get(v)
                .is_some_and(|p| *p != actual.vertices[v])
        }));
        // Distinct physical wall-corner continuations must receive distinct
        // dimension effects, including when their mouth x coordinates agree.
        let ordered = source.vertices.keys().copied().skip(1).collect::<Vec<_>>();
        let upper = ordered[6 * 32 + 1];
        let lower = ordered[6 * 32 + 2];
        let upper_motion = actual.vertices[&upper][2] - source.vertices[&upper][2];
        let lower_motion = actual.vertices[&lower][2] - source.vertices[&lower][2];
        assert!(upper_motion.abs() > 1e-3 && lower_motion.abs() > 1e-3);
        assert!((upper_motion - lower_motion).abs() > 1e-3);
    }
}

#[test]
fn physical_channel_dimensions_and_circular_shoulders() {
    let p = dimensions();
    assert_eq!(channel_sample(0., &p), [-0.8, 0.]);
    assert_eq!(channel_sample(1., &p), [0.8, 0.]);
    assert!((channel_sample(0.5, &p)[1] + 0.35).abs() < 1e-15);
    let arc = std::f64::consts::FRAC_PI_2 * p.shoulder_radius;
    let half = arc + p.depth - p.shoulder_radius + (p.width - 2. * p.shoulder_radius) * 0.5;
    let t = arc * 0.5 / (2. * half);
    let [x, z] = channel_sample(t, &p);
    let center = [-p.width * 0.5, -p.shoulder_radius];
    assert!(((x - center[0]).hypot(z - center[1]) - p.shoulder_radius).abs() < 1e-14);
    let mut raised = p.clone();
    raised.depth = -raised.depth;
    for t in [0., 0.05, 0.15, 0.25, 0.5, 0.75, 1.] {
        let a = channel_sample(t, &p);
        let b = channel_sample(t, &raised);
        assert_eq!(a[0], b[0]);
        assert_eq!(a[1], -b[1]);
    }
    for t in [0., 0.05, 0.15, 0.25, 0.5] {
        let a = channel_sample(t, &p);
        let b = channel_sample(1. - t, &p);
        assert!((a[0] + b[0]).abs() < 1e-14 && (a[1] - b[1]).abs() < 1e-14);
    }
}

#[test]
fn dimensions_generate_different_interior_guides_without_manual_positions() {
    let p = dimensions();
    let mut source = PolyMesh::default();
    let center = add_vertex(&mut source, [0., 0., -0.35]).unwrap();
    let section = (0..9)
        .map(|i| {
            let [x, z] = channel_sample(i as f64 / 8., &p);
            add_vertex(&mut source, [5., x as f32, z as f32]).unwrap()
        })
        .collect::<Vec<_>>();
    let params = Params {
        background: None,
        background_normal: BackgroundNormalPolicy::default(),
        background_mapping: BackgroundMapping::default(),
        boundary_anchor: [5., -0.8, 0.],
        center_anchor: [0., 0., -0.35],
        radial_anchor: [1., 0., -0.35],
        max_motion: 1.,
        iterations: 4096,
        tolerance: 1e-6,
        anchor_tolerance: 1e-5,
        phase: 0,
        max_distance: 1.,
        incoming: vec![p.clone()],
    };
    let initial = vec![[3., 0., -0.35], [3., 0.65, -0.1], [4., 0.4, -0.2]];
    let generate = |params: &Params| {
        let mut points = initial.clone();
        dimension_guides(
            &source,
            std::slice::from_ref(&section),
            params,
            [0., 0., 1.],
            &mut points,
            center,
        )
        .unwrap();
        points
    };
    let baseline = generate(&params);
    for parameter in 0..4 {
        for multiplier in [0.9, 1.1] {
            let mut edited = params.clone();
            let s = &mut edited.incoming[0];
            match parameter {
                0 => s.width *= multiplier,
                1 => s.depth *= multiplier,
                2 => s.shoulder_radius *= multiplier,
                _ => s.blend_length *= multiplier,
            }
            assert_ne!(
                baseline,
                generate(&edited),
                "parameter {parameter}, multiplier {multiplier}"
            );
        }
    }
    let mut offset_source = source.clone();
    offset_source.vertices.get_mut(&center).unwrap()[1] = 2.;
    let mut offset_points = initial.clone();
    dimension_guides(
        &offset_source,
        std::slice::from_ref(&section),
        &params,
        [0., 0., 1.],
        &mut offset_points,
        center,
    )
    .unwrap();
    assert_eq!(
        baseline, offset_points,
        "physical mouth chord, not center-to-mouth vector, defines the section"
    );
    let mut bad = params;
    for v in &section {
        source.vertices.get_mut(v).unwrap()[2] = 0.;
    }
    bad.anchor_tolerance = 1e-5;
    assert!(
        dimension_guides(
            &source,
            &[section],
            &bad,
            [0., 0., 1.],
            &mut initial.clone(),
            center
        )
        .is_err()
    );
}

#[test]
fn raised_y_build_and_bounded_controls() {
    let (mut source, faces, mut params) = source_fixture(3);
    // Exact represented reflection gives a distinct raised-profile case with
    // the same conditioning; this does not stand in for the retained panel.
    for p in source.vertices.values_mut() {
        p[2] = -p[2];
    }
    let reflect = |mut p: [f64; 3]| {
        p[2] = -p[2];
        p
    };
    params.boundary_anchor = reflect(params.boundary_anchor);
    params.center_anchor = reflect(params.center_anchor);
    params.radial_anchor = reflect(params.radial_anchor);
    for incoming in &mut params.incoming {
        incoming.depth = -incoming.depth;
    }
    validate(&source).unwrap();
    let plan = build(&source, &faces, &params).unwrap();
    for v in &plan.vertex_roles["boundary"] {
        assert_eq!(source.vertices[v], plan.topology.vertices[v]);
    }
    for parameter in 0..4 {
        let mut bad = params.clone();
        match parameter {
            0 => bad.incoming[0].width = 0.,
            1 => bad.incoming[0].depth = 0.,
            2 => bad.incoming[0].shoulder_radius = 2.,
            _ => bad.incoming[0].blend_length = f64::NAN,
        }
        assert!(build(&source, &faces, &bad).is_err());
    }
    let mut bad = params.clone();
    bad.max_motion = 1e-9;
    assert!(build(&source, &faces, &bad).is_err());
    let mut bad = params.clone();
    bad.incoming[1].boundary_start = bad.incoming[0].boundary_start;
    assert!(build(&source, &faces, &bad).is_err());
    let mut value = serde_json::to_value(&params).unwrap();
    value
        .as_object_mut()
        .unwrap()
        .insert("position_guides".into(), serde_json::json!([]));
    assert!(serde_json::from_value::<Params>(value).is_err());
}

#[test]
fn ten_star_alternating_template_retains_correspondence_and_motion_bound() {
    let (source, faces, params) = source_fixture_spokes(3, 10);
    let plan = build(&source, &faces, &params).unwrap();
    assert_eq!(plan.output_roles["core"].len(), 30);
    assert_eq!(plan.output_roles["patch"].len(), faces.len());
    let retired = source
        .vertices
        .keys()
        .copied()
        .filter(|v| !plan.topology.vertices.contains_key(v))
        .collect::<Vec<_>>();
    assert_eq!(retired.len(), plan.vertex_roles["interior"].len());
    for (&old, &new) in retired.iter().zip(&plan.vertex_roles["interior"]) {
        let delta = std::array::from_fn(|k| {
            f64::from(plan.topology.vertices[&new][k]) - f64::from(source.vertices[&old][k])
        });
        assert!(dot(delta, delta).sqrt() <= params.max_motion);
    }
    let mut bad = params;
    bad.max_motion = 1e-9;
    assert!(build(&source, &faces, &bad).is_err());
}

/// Offline diagnostic only: explicitly provided frozen fixture and a new local
/// catalog destination. Never executes recipe publication or bypasses its guards.
#[test]
#[ignore = "requires explicit immutable fixture and fresh artifacts/local output"]
fn export_frozen_ideal_coarse_guides() {
    #[derive(Deserialize)]
    struct Fixture {
        source: PolyMesh,
        faces: Vec<FaceId>,
        params: Params,
    }
    let input = std::env::var("MESH_DIMENSIONAL_IDEAL_INPUT").expect("explicit fixture path");
    let output = std::path::PathBuf::from(
        std::env::var("MESH_DIMENSIONAL_IDEAL_OUTPUT").expect("explicit output path"),
    );
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
        .join("artifacts/local");
    let parent = output.parent().unwrap().canonicalize().unwrap();
    assert!(
        parent.starts_with(root.canonicalize().unwrap()),
        "output must be under artifacts/local"
    );
    assert!(
        !output.exists(),
        "never overwrite retained or previous evidence"
    );
    let fixture: Fixture = serde_json::from_slice(&std::fs::read(input).unwrap()).unwrap();
    let guides = shape::ideal_guides(&fixture.source, &fixture.faces, &fixture.params).unwrap();
    let scale = quad_support_rows::feature_scale(&fixture.source, &fixture.faces).unwrap();
    let targets = guides.targets.into_iter().map(|(id,ideal)| serde_json::json!({"vertex":id,"ideal":ideal,"scale":scale,"source":fixture.source.vertices[&id]})).collect::<Vec<_>>();
    std::fs::write(output, serde_json::to_vec_pretty(&serde_json::json!({"kind":"dimensional_coarse_ideal_guides","targets":targets,"scale":scale})).unwrap()).unwrap();
}

fn explicit_background_positive_fixture() -> (PolyMesh, Vec<FaceId>, Params) {
    let (source, faces, mut params) = source_fixture_with_bands(3, 16, true);
    // Independently derived minimum is about0.174: the unchanged2e-6
    // feature-relative placement guard exceeds half a world-f32 ulp near5.
    assert!(quad_support_rows::feature_scale(&source, &faces).unwrap() > 0.15);
    let background = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Plane { size: [30., 30.] }),
        )
        .unwrap(),
    )
    .unwrap();
    params.background = Some(character_topology::ReferenceSurface {
        faces: background.faces.keys().copied().collect(),
        mesh: background,
        max_distance: 2.,
    });
    (source, faces, params)
}

#[test]
fn explicit_background_full_build_preserves_fixed_source_and_rejects_misses() {
    let (source, faces, mut params) = explicit_background_positive_fixture();
    let original = source.clone();
    let result = build(&source, &faces, &params).unwrap();
    assert_eq!(source, original);
    for id in &result.vertex_roles["boundary"] {
        assert_eq!(result.topology.vertices[id], source.vertices[id]);
    }
    for (id, face) in &source.faces {
        if !faces.contains(id) {
            assert_eq!(&result.topology.faces[id], face);
            assert_eq!(
                result.topology.game_attributes.uv1.get(id),
                source.game_attributes.uv1.get(id)
            );
            assert_eq!(
                result.topology.game_attributes.colors.get(id),
                source.game_attributes.colors.get(id)
            );
        }
    }
    assert_eq!(evaluate_reference(&result).unwrap(), result.topology);
    params.background.as_mut().unwrap().max_distance = 0.001;
    assert!(build(&source, &faces, &params).is_err());
    assert_eq!(source, original);
}

#[test]
#[ignore = "requires explicit fresh artifacts/local output for backend integration"]
fn export_explicit_background_positive_fixture() {
    let output = std::path::PathBuf::from(
        std::env::var("MESH_DIMENSIONAL_POSITIVE_OUTPUT").expect("explicit output path"),
    );
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
        .join("artifacts/local")
        .canonicalize()
        .unwrap();
    assert!(
        output
            .parent()
            .unwrap()
            .canonicalize()
            .unwrap()
            .starts_with(root),
        "output must be under artifacts/local"
    );
    let (source, faces, params) = explicit_background_positive_fixture();
    // A fixture is useful as a positive integration control only after the real
    // planner and reference executor accept it with every publication guard.
    let plan = build(&source, &faces, &params).unwrap();
    assert_eq!(evaluate_reference(&plan).unwrap(), plan.topology);
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)
        .unwrap();
    file.write_all(
        &serde_json::to_vec_pretty(
            &serde_json::json!({"source":source,"faces":faces,"params":params}),
        )
        .unwrap(),
    )
    .unwrap();
}

#[test]
fn normal_offset_mapping_is_explicit_and_preserves_legacy_serialization() {
    let (source, faces, mut params) = explicit_background_positive_fixture();
    let legacy = serde_json::to_value(&params).unwrap();
    assert!(legacy.get("background_mapping").is_none());
    params.background_mapping = BackgroundMapping::NormalOffset;
    assert!(
        build(&source, &faces, &params)
            .unwrap_err()
            .to_string()
            .contains("area_weighted_geometric")
    );
    params.background_normal = BackgroundNormalPolicy::AreaWeightedGeometric;
    params.background = None;
    assert!(build(&source, &faces, &params).is_err());
}

#[test]
fn normal_offset_positive_fixture_uses_baseline_bands_and_fixed_mouths() {
    let (source, faces, mut params) = explicit_background_positive_fixture();
    params.background_mapping = BackgroundMapping::NormalOffset;
    params.background_normal = BackgroundNormalPolicy::AreaWeightedGeometric;
    // Declared before execution: a bounded small-motion integration control.
    // This does not change the ordinary-blend fixture or frozen original panel.
    for incoming in &mut params.incoming {
        incoming.blend_length = 1024.;
    }
    let inspected = shape::inspect_normal_mouths(&source, &faces, &params).unwrap();
    assert_eq!(inspected["sections"].as_array().unwrap().len(), 3);
    assert_eq!(
        inspected["sections"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["samples"].as_array().unwrap().len())
            .sum::<usize>(),
        27
    );
    let guides = shape::ideal_guides(&source, &faces, &params).unwrap();
    assert!(
        guides
            .targets
            .iter()
            .any(|(v, p)| *p != source.vertices[v].map(f64::from)),
        "new mapping must actually move at least one topologically matched band control"
    );
    assert_eq!(
        guides.targets[&guides.center],
        source.vertices[&guides.center].map(f64::from),
        "unclaimed central control remains exact before existing core reconstruction"
    );
    let source_feature = quad_support_rows::feature_scale(&source, &faces).unwrap();
    assert!(source_feature > 0.15);
    let max_motion = guides
        .targets
        .iter()
        .map(|(v, p)| {
            let d = std::array::from_fn(|k| p[k] - f64::from(source.vertices[v][k]));
            dot(d, d).sqrt()
        })
        .fold(0., f64::max);
    assert!(
        max_motion > 1e-7 && max_motion < 1e-3,
        "predeclared nonzero small-motion budget: {max_motion}"
    );
    assert!(
        guides
            .targets
            .iter()
            .any(|(v, p)| p.map(|x| x as f32) != source.vertices[v]),
        "motion must survive representation"
    );
    for edit in [0, 1] {
        let mut changed = params.clone();
        for incoming in &mut changed.incoming {
            if edit == 0 {
                incoming.width *= 1.1;
            } else {
                incoming.depth *= 1.1;
            }
        }
        let edited = shape::ideal_guides(&source, &faces, &changed).unwrap();
        assert!(
            edited
                .targets
                .iter()
                .any(|(v, p)| p.map(|x| x as f32) != guides.targets[v].map(|x| x as f32)),
            "width/depth edit must change represented guides"
        );
    }
    let result = build(&source, &faces, &params).unwrap();
    for v in &result.vertex_roles["boundary"] {
        assert_eq!(result.topology.vertices[v], source.vertices[v]);
    }
    assert_eq!(evaluate_reference(&result).unwrap(), result.topology);
}

#[test]
#[ignore = "explicit frozen inverse-mouth diagnostic; requires fresh local output"]
fn inspect_frozen_normal_offset_mouths() {
    #[derive(Deserialize)]
    struct Fixture {
        source: PolyMesh,
        faces: Vec<FaceId>,
        params: Params,
    }
    let input = std::path::PathBuf::from(
        std::env::var_os("MESH_DIMENSIONAL_IDEAL_INPUT").expect("explicit input"),
    );
    let output = std::path::PathBuf::from(
        std::env::var_os("MESH_DIMENSIONAL_IDEAL_OUTPUT").expect("explicit output"),
    );
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../artifacts/local")
        .canonicalize()
        .unwrap();
    assert!(output.is_absolute());
    let parent = output.parent().unwrap().canonicalize().unwrap();
    assert!(parent.starts_with(root));
    let fixture: Fixture = serde_json::from_slice(&std::fs::read(input).unwrap()).unwrap();
    let report =
        shape::inspect_normal_mouths(&fixture.source, &fixture.faces, &fixture.params).unwrap();
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(parent.join(output.file_name().unwrap()))
        .unwrap();
    file.write_all(&serde_json::to_vec_pretty(&report).unwrap())
        .unwrap();
}

#[test]
fn normal_offset_ordinary_blend_retains_result_precision_rejection() {
    let (source, faces, mut params) = explicit_background_positive_fixture();
    params.background_mapping = BackgroundMapping::NormalOffset;
    params.background_normal = BackgroundNormalPolicy::AreaWeightedGeometric;
    let error = build(&source, &faces, &params).unwrap_err().to_string();
    assert!(
        error.contains("coarse full-profile precision audit"),
        "{error}"
    );
    assert!(
        error.contains("dimension-relative f32 placement bound"),
        "{error}"
    );
}

#[test]
#[ignore = "actual normal-offset synthetic target/precision diagnostic; fresh local output required"]
fn export_normal_offset_precision_diagnostic() {
    let output = std::path::PathBuf::from(
        std::env::var_os("MESH_DIMENSIONAL_IDEAL_OUTPUT").expect("explicit output"),
    );
    assert!(output.is_absolute());
    let parent = output.parent().unwrap().canonicalize().unwrap();
    let local = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../artifacts/local")
        .canonicalize()
        .unwrap();
    assert!(parent.starts_with(local));
    let (source, faces, mut params) = explicit_background_positive_fixture();
    params.background_mapping = BackgroundMapping::NormalOffset;
    params.background_normal = BackgroundNormalPolicy::AreaWeightedGeometric;
    let mut rows = Vec::new();
    for blend in [2., 1024.] {
        for incoming in &mut params.incoming {
            incoming.blend_length = blend;
        }
        let guides = shape::ideal_guides(&source, &faces, &params).unwrap();
        let mut represented = source.clone();
        for (&v, p) in &guides.targets {
            represented.vertices.insert(v, p.map(|x| x as f32));
        }
        let position = |v: VertexId| {
            guides
                .targets
                .get(&v)
                .copied()
                .unwrap_or(source.vertices[&v].map(f64::from))
        };
        let difference = |a: [f64; 3], b: [f64; 3]| std::array::from_fn(|k| a[k] - b[k]);
        let mut feature = f64::INFINITY;
        for id in &faces {
            let f = &represented.faces[id];
            for (i, j) in f.boundary_corner_pairs().unwrap() {
                let d = difference(position(f.vertices[i]), position(f.vertices[j]));
                feature = feature.min(dot(d, d).sqrt());
            }
            for tri in face_triangles(&represented, f).unwrap() {
                let p = tri.map(|i| position(f.vertices[i]));
                let n = cross(difference(p[1], p[0]), difference(p[2], p[0]));
                let area = dot(n, n).sqrt();
                for i in 0..3 {
                    let d = difference(p[(i + 1) % 3], p[i]);
                    feature = feature.min(area / dot(d, d).sqrt());
                }
            }
        }
        let targets=guides.targets.iter().map(|(&v,&p)| {
            let errors=p.into_iter().zip(represented.vertices[&v]).map(|(a,b)|(a-f64::from(b)).abs()).collect::<Vec<_>>();
            let bound=feature*2e-6;
            let violates=errors.iter().any(|e|*e>bound);
            serde_json::json!({"vertex":v,"source":source.vertices[&v],"ideal":p,"nearest_f32":represented.vertices[&v],"coordinate_errors":errors,"bound":bound,"violates_placement":violates})
        }).collect::<Vec<_>>();
        rows.push(serde_json::json!({"blend_length":blend,"source_feature":quad_support_rows::feature_scale(&source,&faces).unwrap(),"ideal_result_feature":feature,"result_placement_bound":feature*2e-6,"targets":targets,"build_result":match build(&source,&faces,&params){Ok(_)=>"passed".to_string(),Err(e)=>e.to_string()}}));
    }
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(parent.join(output.file_name().unwrap()))
        .unwrap();
    file.write_all(&serde_json::to_vec_pretty(&serde_json::json!({"scope":"synthetic model diagnostic; original panel and production precision unchanged","source":source,"faces":faces,"params":params,"variants":rows})).unwrap()).unwrap();
}
