use mesh_model::{guided_irregular_quad_fill::*, *};
use std::collections::BTreeSet;

fn fixture(count: usize) -> (PolyMesh, Vec<EdgeId>) {
    let points = (0..count)
        .map(|i| {
            let a = std::f64::consts::TAU * i as f64 / count as f64;
            [a.cos() as f32 * 3., a.sin() as f32 * 3., 0.]
        })
        .collect::<Vec<_>>();
    fixture_points(points)
}
fn fixture_points(points: Vec<[f32; 3]>) -> (PolyMesh, Vec<EdgeId>) {
    let count = points.len();
    let center: [f32; 3] =
        std::array::from_fn(|k| points.iter().map(|p| p[k]).sum::<f32>() / count as f32);
    let mut obj = String::new();
    for p in points.iter().copied().chain(points.iter().map(|p| {
        [
            center[0] + (p[0] - center[0]) * 1.5,
            center[1] + (p[1] - center[1]) * 1.5,
            0.,
        ]
    })) {
        obj.push_str(&format!("v {} {} {}\n", p[0], p[1], p[2]));
    }
    for i in 0..count {
        let j = (i + 1) % count;
        obj.push_str(&format!(
            "f {} {} {} {}\n",
            i + 1,
            i + count + 1,
            j + count + 1,
            j + 1
        ));
    }
    let mut mesh = obj::import_obj(&obj, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    let inner = mesh
        .vertices
        .iter()
        .filter_map(|(&v, p)| points.contains(p).then_some(v))
        .collect::<BTreeSet<_>>();
    let edges = mesh
        .edges
        .iter()
        .filter_map(|(&id, e)| e.vertices.iter().all(|v| inner.contains(v)).then_some(id))
        .collect::<Vec<_>>();
    for (&id, face) in &mut mesh.faces {
        face.material = 8;
        face.shading = FaceShading::Smooth;
        for uv in &mut face.corner_uvs {
            uv[0] += id.0 as f32 * 0.01;
        }
        mesh.game_attributes
            .uv1
            .insert(id, face.corner_uvs.iter().map(|p| [p[1], p[0]]).collect());
        mesh.game_attributes
            .colors
            .insert(id, vec![[0.2, 0.3, 0.4, 1.]; 4]);
    }
    for (i, id) in edges.iter().enumerate() {
        let edge = mesh.edges.get_mut(id).unwrap();
        edge.seam = i % 2 == 0;
        edge.crease = 0.25;
    }
    (mesh, edges)
}

#[test]
fn generated_fill_accepts_genuinely_irregular_boundary_with_unequal_semantic_sides() {
    let points = vec![
        [0., 0., 0.],
        [1., -0.3, 0.],
        [2., 0., 0.],
        [2.2, 1., 0.],
        [1.3, 2., 0.],
        [0., 1.2, 0.],
    ];
    let (source, edges) = fixture_points(points);
    let saved = source.clone();
    let mut p = params(vec![1; 3]);
    p.boundary_anchor = [0., 0., 0.];
    let plan = build(&source, &edges, &p).unwrap();
    let mesh = evaluate_reference(&plan).unwrap();
    assert_eq!(plan.output_roles["fill"].len(), 3);
    assert!((area(&mesh, &plan.output_roles["fill"]) - 3.63).abs() < 1e-6);
    for id in &plan.output_roles["fill"] {
        assert_eq!(mesh.faces[id].vertices.len(), 4);
    }
    for (id, position) in &source.vertices {
        assert_eq!(mesh.vertices[id], *position);
    }
    for (id, edge) in &source.edges {
        assert_eq!(mesh.edges[id], *edge);
    }
    for (id, face) in &source.faces {
        assert_eq!(mesh.faces[id], *face);
    }
    for (id, uv1) in &source.game_attributes.uv1 {
        assert_eq!(mesh.game_attributes.uv1[id], *uv1);
    }
    for (id, color) in &source.game_attributes.colors {
        assert_eq!(mesh.game_attributes.colors[id], *color);
    }
    assert_eq!(source, saved);
}
fn params(spoke_lengths: Vec<u32>) -> Params {
    Params {
        boundary_anchor: [3., 0., 0.],
        anchor_tolerance: 1e-4,
        projection_normal: [0., 0., 1.],
        spoke_lengths,
        center: None,
        iterations: 4096,
        tolerance: 1e-6,
        material: 12,
        reference: None,
    }
}
fn area(mesh: &PolyMesh, faces: &[FaceId]) -> f64 {
    faces
        .iter()
        .map(|id| {
            let q = &mesh.faces[id].vertices;
            (0..q.len())
                .map(|i| {
                    let a = mesh.vertices[&q[i]];
                    let b = mesh.vertices[&q[(i + 1) % q.len()]];
                    f64::from(a[0]) * f64::from(b[1]) - f64::from(b[0]) * f64::from(a[1])
                })
                .sum::<f64>()
                * 0.5
        })
        .sum()
}

#[test]
fn generated_three_four_and_five_sector_disks_have_independent_area_euler_and_valence() {
    for radii in [
        vec![1; 3],
        vec![2, 2, 2],
        vec![1, 2, 3],
        vec![1, 2, 1, 2],
        vec![1; 5],
        vec![2, 2, 2, 2, 2],
    ] {
        let count = 2 * radii.iter().sum::<u32>() as usize;
        let expected_faces = (0..radii.len())
            .map(|i| radii[i] * radii[(i + 1) % radii.len()])
            .sum::<u32>() as usize;
        let (source, edges) = fixture(count);
        let plan = build(&source, &edges, &params(radii.clone())).unwrap();
        let mesh = evaluate_reference(&plan).unwrap();
        validate(&mesh).unwrap();
        let patch = &plan.output_roles["fill"];
        assert_eq!(patch, &plan.output_roles["patch"]);
        assert_eq!(patch.len(), expected_faces);
        assert_eq!(
            plan.vertex_roles["interior"].len(),
            1 + expected_faces - count / 2
        );
        let vertices = count + plan.vertex_roles["interior"].len();
        let edge_count = count + plan.edge_roles["interior"].len();
        assert_eq!(
            vertices as isize - edge_count as isize + patch.len() as isize,
            1
        );
        let expected_area = count as f64 * 4.5 * (std::f64::consts::TAU / count as f64).sin();
        assert!((area(&mesh, patch) - expected_area).abs() < 1e-5);
        assert_eq!(plan.edge_roles["boundary"].len(), count);
        let boundary_scale = plan.edge_roles["boundary"]
            .iter()
            .map(|id| {
                let [a, b] = mesh.edges[id].vertices.map(|v| mesh.vertices[&v]);
                (0..3)
                    .map(|k| f64::from(a[k] - b[k]).powi(2))
                    .sum::<f64>()
                    .sqrt()
            })
            .fold(f64::INFINITY, f64::min);
        for id in &plan.vertex_roles["interior"] {
            let neighbors = mesh
                .edges
                .values()
                .filter_map(|edge| {
                    if edge.vertices[0] == *id {
                        Some(edge.vertices[1])
                    } else if edge.vertices[1] == *id {
                        Some(edge.vertices[0])
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>();
            let error = (0..3)
                .map(|k| {
                    let mean = neighbors
                        .iter()
                        .map(|v| f64::from(mesh.vertices[v][k]))
                        .sum::<f64>()
                        / neighbors.len() as f64;
                    (mean - f64::from(mesh.vertices[id][k])).powi(2)
                })
                .sum::<f64>()
                .sqrt();
            assert!(error / boundary_scale <= 1e-6);
        }
        let center = plan.vertex_roles["center"][0];
        assert_eq!(
            mesh.edges
                .values()
                .filter(|e| e.vertices.contains(&center))
                .count(),
            radii.len()
        );
        for valence in 3..=5 {
            for id in &plan.vertex_roles[&format!("poles_{valence}")] {
                assert_eq!(
                    mesh.edges
                        .values()
                        .filter(|e| e.vertices.contains(id))
                        .count(),
                    valence
                );
            }
        }
        assert_eq!(
            plan.vertex_roles["poles_3"].len(),
            usize::from(radii.len() == 3)
        );
        assert_eq!(
            plan.vertex_roles["poles_5"].len(),
            usize::from(radii.len() == 5)
        );
        for (id, p) in &source.vertices {
            assert_eq!(mesh.vertices[id], *p);
        }
        for (id, edge) in &source.edges {
            assert_eq!(mesh.edges[id], *edge);
        }
        for (id, face) in &source.faces {
            assert_eq!(mesh.faces[id], *face);
            assert_eq!(mesh.game_attributes.uv1[id], source.game_attributes.uv1[id]);
            assert_eq!(
                mesh.game_attributes.colors[id],
                source.game_attributes.colors[id]
            );
        }
        for id in patch {
            let face = &mesh.faces[id];
            assert_eq!(face.vertices.len(), 4);
            assert_eq!(face.material, 12);
            assert_eq!(face.shading, FaceShading::Flat);
            assert_eq!(mesh.game_attributes.uv1[id], face.corner_uvs);
            assert!(
                face.corner_uvs
                    .iter()
                    .flatten()
                    .all(|x| (0. ..=1.).contains(x))
            );
            assert_eq!(mesh.game_attributes.colors[id], vec![[1.; 4]; 4]);
            assert_eq!(plan.provenance[id].len(), count);
        }
        let mut reordered = edges.clone();
        reordered.reverse();
        assert_eq!(
            plan.topology,
            build(&source, &reordered, &params(radii)).unwrap().topology
        );
    }
}

#[test]
fn hard_center_guide_drives_free_interiors_and_stays_exact() {
    let (source, edges) = fixture(20);
    let mut p = params(vec![2; 5]);
    let baseline = build(&source, &edges, &p).unwrap();
    p.center = Some([0.1, 0.05, 0.]);
    let guided = build(&source, &edges, &p).unwrap();
    let center = guided.vertex_roles["center"][0];
    assert_eq!(guided.topology.vertices[&center], p.center.unwrap());
    assert!(
        guided.vertex_roles["interior"]
            .iter()
            .skip(1)
            .any(|id| guided.topology.vertices[id] != baseline.topology.vertices[id])
    );
    for id in &guided.vertex_roles["boundary"] {
        assert_eq!(guided.topology.vertices[id], source.vertices[id]);
    }
}

#[test]
fn reference_projects_free_vertices_but_preserves_hard_center_and_boundary() {
    let (source, edges) = fixture(12);
    let reference = obj::import_obj(
        "v -5 -5 0.02\nv 5 -5 0.02\nv 5 5 0.02\nv -5 5 0.02\nf 1 2 3 4\n",
        &obj::ImportOptions::default(),
        1,
    )
    .unwrap()
    .mesh;
    let mut p = params(vec![2; 3]);
    p.center = Some([0., 0., 0.01]);
    p.reference = Some(character_topology::ReferenceSurface {
        faces: reference.faces.keys().copied().collect(),
        mesh: reference,
        max_distance: 0.1,
    });
    let plan = build(&source, &edges, &p).unwrap();
    assert_eq!(
        plan.topology.vertices[&plan.vertex_roles["center"][0]],
        p.center.unwrap()
    );
    for id in plan.vertex_roles["interior"].iter().skip(1) {
        assert_eq!(plan.topology.vertices[id][2], 0.02);
    }
    for id in &plan.vertex_roles["boundary"] {
        assert_eq!(plan.topology.vertices[id], source.vertices[id]);
    }
    p.reference.as_mut().unwrap().max_distance = 0.0001;
    assert!(build(&source, &edges, &p).is_err());
}

#[test]
fn hard_center_only_layouts_accept_reference_without_projecting_and_validate_it() {
    let reference = obj::import_obj(
        "v -5 -5 2\nv 5 -5 2\nv 5 5 2\nv -5 5 2\nf 1 2 3 4\n",
        &obj::ImportOptions::default(),
        1,
    )
    .unwrap()
    .mesh;
    for spokes in 3..=5 {
        let (source, edges) = fixture(2 * spokes);
        let mut p = params(vec![1; spokes]);
        p.center = Some([0., 0., 0.]);
        // The reference is deliberately farther away than max_distance: there
        // are no free vertices, so the hard center must remain off-reference.
        p.reference = Some(character_topology::ReferenceSurface {
            faces: reference.faces.keys().copied().collect(),
            mesh: reference.clone(),
            max_distance: 0.01,
        });
        let plan = build(&source, &edges, &p).unwrap();
        assert_eq!(plan.vertex_roles["interior"], plan.vertex_roles["center"]);
        assert_eq!(
            plan.topology.vertices[&plan.vertex_roles["center"][0]],
            [0.; 3]
        );
        for distance in [0., -1., f32::NAN, 1_000_001.] {
            let mut bad = p.clone();
            bad.reference.as_mut().unwrap().max_distance = distance;
            assert!(build(&source, &edges, &bad).is_err());
        }
        let mut bad = p.clone();
        bad.reference.as_mut().unwrap().faces.clear();
        assert!(build(&source, &edges, &bad).is_err());
        let mut bad = p.clone();
        bad.reference.as_mut().unwrap().faces.push(FaceId(u64::MAX));
        assert!(build(&source, &edges, &bad).is_err());
        let mut bad = p;
        bad.reference
            .as_mut()
            .unwrap()
            .mesh
            .vertices
            .values_mut()
            .next()
            .unwrap()[0] = f32::NAN;
        assert!(build(&source, &edges, &bad).is_err());
    }
}

#[test]
fn invalid_counts_anchors_folds_channels_and_nonconvergence_reject_without_changes() {
    let (source, edges) = fixture(12);
    let saved = source.clone();
    let mut cases = vec![];
    let mut p = params(vec![2; 2]);
    cases.push(p.clone());
    p.spoke_lengths = vec![0, 3, 3];
    cases.push(p);
    cases.push(params(vec![1, 1, 1]));
    cases.push(params(vec![8; 5]));
    let mut p = params(vec![2; 3]);
    p.anchor_tolerance = 10.;
    cases.push(p);
    let mut p = params(vec![2; 3]);
    p.center = Some([9., 0., 0.]);
    cases.push(p);
    let mut p = params(vec![2; 3]);
    p.projection_normal = [0., 0., -1.];
    cases.push(p);
    let mut p = params(vec![2; 3]);
    p.iterations = 1;
    cases.push(p);
    let mut p = params(vec![2; 3]);
    p.tolerance = 1e-12;
    cases.push(p);
    for p in cases {
        assert!(build(&source, &edges, &p).is_err(), "{p:?}");
        assert_eq!(source, saved);
    }
    assert!(build(&source, &edges[..11], &params(vec![2; 3])).is_err());
    let mut duplicate = edges.clone();
    duplicate[0] = duplicate[1];
    assert!(build(&source, &duplicate, &params(vec![2; 3])).is_err());
    let mut channels = source.clone();
    channels.game_attributes.uv1.pop_first();
    assert!(build(&channels, &edges, &params(vec![2; 3])).is_err());
}

#[test]
fn unresolved_origin_scale_and_unknown_fields_reject() {
    let (mut source, edges) = fixture(12);
    for p in source.vertices.values_mut() {
        p[2] = 1e9;
    }
    let mut p = params(vec![2; 3]);
    p.boundary_anchor[2] = 1e9;
    assert!(
        build(&source, &edges, &p)
            .unwrap_err()
            .to_string()
            .contains("f32")
    );
    let mut value = serde_json::to_value(params(vec![2; 3])).unwrap();
    value["quads"] = serde_json::json!([]);
    assert!(serde_json::from_value::<Params>(value).is_err());
}
