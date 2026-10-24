use mesh_model::{quad_chain_bevel::*, *};
use std::collections::BTreeSet;

fn strip(curved: bool) -> (PolyMesh, Vec<EdgeId>) {
    let mut text = String::new();
    for y in 0..5 {
        for x in [-2., 0., 2.] {
            text.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for y in 0..4 {
        for x in 0..2 {
            let a = y * 3 + x + 1;
            text.push_str(&format!("f {} {} {} {}\n", a, a + 1, a + 4, a + 3));
        }
    }
    let mut mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for p in mesh.vertices.values_mut() {
        // A 90-degree wedge; the additional xy term explicitly warps each quad.
        p[2] = -p[0].abs()
            + if curved {
                0.04 * p[1] * p[1] + 0.03 * p[0] * p[1]
            } else {
                0.
            };
    }
    for face in mesh.faces.values_mut() {
        face.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        face.material = 3;
        face.shading = FaceShading::Smooth;
        face.corner_uvs = face
            .vertices
            .iter()
            .map(|v| {
                let p = mesh.vertices[v];
                [p[0], p[1]]
            })
            .collect();
    }
    for (&id, face) in &mesh.faces {
        mesh.game_attributes.uv1.insert(
            id,
            face.corner_uvs
                .iter()
                .map(|uv| uv.map(|x| x * 0.25))
                .collect(),
        );
        mesh.game_attributes.colors.insert(
            id,
            face.vertices
                .iter()
                .map(|v| {
                    let p = mesh.vertices[v];
                    [(p[0] + 2.) * 0.25, p[1] * 0.25, 0.5, 1.]
                })
                .collect(),
        );
    }
    let edges = mesh
        .edges
        .iter()
        .filter_map(|(&id, e)| {
            e.vertices
                .iter()
                .all(|v| mesh.vertices[v][0] == 0.)
                .then_some(id)
        })
        .collect();
    validate(&mesh).unwrap();
    (mesh, edges)
}
fn parameters() -> Params {
    Params {
        width: 0.25,
        profile: vec![
            [1., 0.],
            [0.5625, 0.0625],
            [0.25, 0.25],
            [0.0625, 0.5625],
            [0., 1.],
        ],
    }
}
fn subtract(a: [f32; 3], b: [f32; 3]) -> [f64; 3] {
    std::array::from_fn(|k| f64::from(a[k]) - f64::from(b[k]))
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn area(mesh: &PolyMesh, ids: &[FaceId]) -> f64 {
    ids.iter()
        .map(|id| {
            let face = &mesh.faces[id];
            face_triangles(mesh, face)
                .unwrap()
                .iter()
                .map(|t| {
                    let p = t.map(|i| mesh.vertices[&face.vertices[i]]);
                    let n = cross(subtract(p[1], p[0]), subtract(p[2], p[0]));
                    n.iter().map(|x| x * x).sum::<f64>().sqrt() * 0.5
                })
                .sum::<f64>()
        })
        .sum()
}
#[test]
fn wedge_sections_have_physical_setbacks_and_independent_band_areas() {
    let (source, edges) = strip(false);
    let p = parameters();
    let plan = build(&source, &edges, &p).unwrap();
    let mesh = evaluate_reference(&plan).unwrap();
    validate(&mesh).unwrap();
    assert_eq!(plan.output_roles["bevel"].len(), 16);
    assert_eq!(plan.output_roles["shoulders"].len(), 8);
    assert_eq!(plan.output_roles["tips"].len(), 8);
    assert_eq!(plan.vertex_roles["tips"].len(), 2);
    let w = p.width / 2f64.sqrt();
    for (j, profile) in p.profile.iter().enumerate() {
        for (&v, station) in plan.vertex_roles[&format!("profile_{j}")].iter().zip(0..5) {
            let actual = mesh.vertices[&v];
            let taper = if station == 0 || station == 4 { 0. } else { 1. };
            let expected = [
                (profile[1] - profile[0]) * w * taper,
                station as f64,
                -(profile[0] + profile[1]) * w * taper,
            ];
            for (a, b) in actual.iter().zip(expected) {
                assert!((f64::from(*a) - b).abs() < 1e-7, "{actual:?} {expected:?}");
            }
        }
    }
    // Interior intervals have identical sections, so each profile band has
    // area 2*section-segment length there. The two pointed ends contribute
    // one triangle apiece, each with area half the cross product below.
    let section: Vec<[f64; 3]> = p
        .profile
        .iter()
        .map(|q| [(q[1] - q[0]) * w, 0., -(q[0] + q[1]) * w])
        .collect();
    for j in 0..p.profile.len() - 1 {
        let a = section[j];
        let b = section[j + 1];
        let d: [f64; 3] = std::array::from_fn(|k| b[k] - a[k]);
        let length = d.iter().map(|x| x * x).sum::<f64>().sqrt();
        let n = cross([a[0], 1., a[2]], [b[0], 1., b[2]]);
        let expected = 2. * length + n.iter().map(|x| x * x).sum::<f64>().sqrt();
        assert!((area(&mesh, &plan.output_roles[&format!("profile_{j}")]) - expected).abs() < 2e-7);
    }
    assert_eq!(
        mesh.vertices.len() as isize - mesh.edges.len() as isize + mesh.faces.len() as isize,
        1
    );
    // The original collar boundary remains attached with its exact IDs/fields.
    for (&id, old) in &source.edges {
        if let Some(new) = mesh.edges.get(&id) {
            assert_eq!(old, new);
        }
    }
    for (&id, old) in &source.vertices {
        if let Some(new) = mesh.vertices.get(&id) {
            assert_eq!(old, new);
        }
    }
    for (&id, face) in &mesh.faces {
        assert_eq!(face.material, 3);
        assert_eq!(face.shading, FaceShading::Smooth);
        assert!(plan.provenance[&id].len() == 1 || plan.provenance[&id].len() == 2);
        assert!(mesh.game_attributes.uv1.contains_key(&id));
        assert!(mesh.game_attributes.colors.contains_key(&id));
        if plan.output_roles["shoulders"].contains(&id) {
            for (i, v) in face.vertices.iter().enumerate() {
                let q = mesh.vertices[v];
                assert!((face.corner_uvs[i][0] - q[0]).abs() < 1e-6);
                assert!((face.corner_uvs[i][1] - q[1]).abs() < 1e-6);
                assert_eq!(
                    mesh.game_attributes.uv1[&id][i],
                    face.corner_uvs[i].map(|x| x * 0.25)
                );
            }
        }
    }
}
#[test]
fn curved_valence_four_warped_quad_collar_retains_endpoints_and_outside() {
    let (source, all) = strip(true);
    // A bounded subchain leaves one pair of source quads outside the collar.
    let edges = all
        .iter()
        .copied()
        .filter(|e| {
            source.edges[e]
                .vertices
                .iter()
                .all(|v| source.vertices[v][1] >= 1.)
        })
        .collect::<Vec<_>>();
    let plan = build(&source, &edges, &parameters()).unwrap();
    let mesh = evaluate_reference(&plan).unwrap();
    validate(&mesh).unwrap();
    let touched = plan
        .provenance
        .values()
        .flatten()
        .copied()
        .collect::<BTreeSet<_>>();
    // Existing unchanged faces have their own identity provenance.
    let retired = source
        .faces
        .keys()
        .filter(|id| !mesh.faces.contains_key(id))
        .copied()
        .collect::<BTreeSet<_>>();
    assert_eq!(retired.len(), 6);
    assert!(retired.is_subset(&touched));
    for (&id, old) in &source.faces {
        if !retired.contains(&id) {
            assert_eq!(mesh.faces[&id], *old);
            assert_eq!(
                mesh.game_attributes.uv1[&id],
                source.game_attributes.uv1[&id]
            );
            assert_eq!(
                mesh.game_attributes.colors[&id],
                source.game_attributes.colors[&id]
            );
        }
    }
    for tip in &plan.vertex_roles["tips"] {
        assert_eq!(mesh.vertices[tip], source.vertices[tip]);
    }
    assert!(mesh.faces.values().any(|f| f.vertices.len() == 3));
    assert!(
        mesh.faces
            .values()
            .filter(|f| f.vertices.len() == 4)
            .all(|f| f.quad_diagonal.is_some())
    );
}
fn closed_strip() -> (PolyMesh, Vec<EdgeId>) {
    let mut text = String::new();
    for (radius, z) in [(2., -1.), (2.5, 0.), (2., 1.)] {
        for i in 0..8 {
            let t = i as f64 * std::f64::consts::TAU / 8.;
            text.push_str(&format!(
                "v {} {} {z}\n",
                radius * t.cos(),
                radius * t.sin()
            ));
        }
    }
    for ring in 0..2 {
        for i in 0..8 {
            let a = ring * 8 + i + 1;
            let b = ring * 8 + (i + 1) % 8 + 1;
            text.push_str(&format!("f {a} {b} {} {}\n", b + 8, a + 8));
        }
    }
    let mut mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for f in mesh.faces.values_mut() {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    }
    let edges = mesh
        .edges
        .iter()
        .filter_map(|(&id, e)| {
            e.vertices
                .iter()
                .all(|v| mesh.vertices[v][2] == 0.)
                .then_some(id)
        })
        .collect();
    (mesh, edges)
}
#[test]
fn closed_curved_loop_has_no_tips_and_preserves_annular_topology() {
    let (source, edges) = closed_strip();
    let p = build(&source, &edges, &parameters()).unwrap();
    let mesh = evaluate_reference(&p).unwrap();
    validate(&mesh).unwrap();
    assert!(p.output_roles["tips"].is_empty());
    assert!(p.vertex_roles["tips"].is_empty());
    assert_eq!(p.output_roles["bevel"].len(), 32);
    assert!(mesh.faces.values().all(|f| f.vertices.len() == 4));
    assert_eq!(
        mesh.vertices.len() as isize - mesh.edges.len() as isize + mesh.faces.len() as isize,
        0
    );
    for j in 0..parameters().profile.len() {
        assert_eq!(p.edge_roles[&format!("profile_{j}")].len(), 8);
    }
}
#[test]
fn invalid_bounds_fields_topology_and_precision_reject_without_mutation() {
    let (source, edges) = strip(false);
    let saved = source.clone();
    let mut invalid = vec![];
    for width in [0., -1., f64::NAN, f64::INFINITY, 1e-14, 1.5] {
        let mut p = parameters();
        p.width = width;
        invalid.push(p);
    }
    for profile in [
        vec![],
        vec![[1., 0.]],
        vec![[1., 0.], [0.7, 0.7], [0., 1.]],
        vec![[1., 0.], [0.4, 0.2], [0.5, 0.3], [0., 1.]],
        vec![[1., 0.], [0., f64::NAN]],
        vec![[0.9, 0.], [0., 1.]],
    ] {
        let mut p = parameters();
        p.profile = profile;
        invalid.push(p);
    }
    for p in invalid {
        assert!(build(&source, &edges, &p).is_err(), "{p:?}");
        assert_eq!(source, saved);
    }
    for selected in [
        vec![],
        vec![edges[0]],
        vec![edges[0], edges[0]],
        vec![edges[0], EdgeId(u64::MAX)],
        vec![edges[0], edges[3]],
    ] {
        assert!(build(&source, &selected, &parameters()).is_err());
        assert_eq!(source, saved);
    }
    let mut protected = source.clone();
    protected.edges.get_mut(&edges[0]).unwrap().crease = 0.5;
    let before = protected.clone();
    assert!(build(&protected, &edges, &parameters()).is_err());
    assert_eq!(protected, before);
    let mut attributes = source.clone();
    let id = *attributes.faces.keys().next().unwrap();
    attributes.faces.get_mut(&id).unwrap().material = 9;
    let before = attributes.clone();
    assert!(build(&attributes, &edges, &parameters()).is_err());
    assert_eq!(attributes, before);
    let mut translated = source.clone();
    for p in translated.vertices.values_mut() {
        p[0] += 1e7;
    }
    let before = translated.clone();
    assert!(build(&translated, &edges, &parameters()).is_err());
    assert_eq!(translated, before);
}
#[test]
fn input_edge_order_is_irrelevant_and_authored_f64_is_not_prerounded() {
    let (source, edges) = strip(false);
    let mut reverse = edges.clone();
    reverse.reverse();
    let first = build(&source, &edges, &parameters()).unwrap();
    let second = build(&source, &reverse, &parameters()).unwrap();
    assert_eq!(first, second);
    // Positive f64 width is checked before conversion; a tiny request cannot
    // silently become an accepted zero-width bevel after f32 representation.
    let mut p = parameters();
    p.width = f64::MIN_POSITIVE;
    assert!(build(&source, &edges, &p).is_err());
    let serialized = serde_json::to_string(&Params {
        width: 0.25000000000000006,
        profile: parameters().profile,
    })
    .unwrap();
    let roundtrip: Params = serde_json::from_str(&serialized).unwrap();
    assert_eq!(roundtrip.width.to_bits(), 0.25000000000000006f64.to_bits());
}

#[test]
fn shortened_transverse_edges_keep_source_policies() {
    let (mut source, edges) = strip(false);
    for (&id, edge) in &mut source.edges {
        if !edges.contains(&id) {
            edge.seam = true;
            edge.crease = 0.375;
        }
    }
    let p = build(&source, &edges, &parameters()).unwrap();
    let mesh = evaluate_reference(&p).unwrap();
    for (&id, edge) in &source.edges {
        if let Some(retained) = mesh.edges.get(&id) {
            assert_eq!(retained, edge);
        }
    }
    for name in ["rail_left", "rail_right"] {
        for &v in &p.vertex_roles[name] {
            if source.vertices.contains_key(&v) {
                continue;
            }
            let shortened = mesh
                .edges
                .values()
                .filter(|e| {
                    e.vertices.contains(&v)
                        && e.vertices
                            .iter()
                            .any(|w| source.vertices.get(w).is_some_and(|q| q[0].abs() == 2.))
                })
                .collect::<Vec<_>>();
            assert_eq!(shortened.len(), 1);
            assert!(shortened[0].seam);
            assert_eq!(shortened[0].crease, 0.375);
        }
    }
}
#[test]
fn collision_with_an_unchanged_external_face_rejects_atomically() {
    let (mut source, edges) = strip(false);
    let mut vertices = vec![];
    for point in [[-0.08, 1.75, -0.1], [0.08, 1.75, -0.1], [0., 2.25, -0.1]] {
        let v = VertexId(source.next_id);
        source.next_id += 1;
        source.vertices.insert(v, point);
        vertices.push(v);
    }
    let owner = FaceId(source.next_id);
    source.next_id += 1;
    source.faces.insert(
        owner,
        PolyFace {
            vertices: vertices.clone(),
            corner_uvs: vec![[0., 0.], [1., 0.], [0., 1.]],
            material: 0,
            shading: FaceShading::Flat,
            quad_diagonal: None,
            hole_starts: vec![],
            hole_names: vec![],
        },
    );
    for i in 0..3 {
        let id = EdgeId(source.next_id);
        source.next_id += 1;
        source.edges.insert(
            id,
            PolyEdge {
                vertices: [vertices[i], vertices[(i + 1) % 3]],
                seam: false,
                crease: 0.,
            },
        );
    }
    validate(&source).unwrap();
    let before = source.clone();
    assert!(matches!(
        build(&source, &edges, &parameters()),
        Err(ModelError::Intersection { .. })
    ));
    assert_eq!(source, before);
}

#[test]
fn procedural_curved_panel_with_profiled_open_tips_survives_subdivision() {
    fn apply(source: &PolyMesh, operation: Operation) -> PolyMesh {
        evaluate_reference(&plan(source, &operation).unwrap()).unwrap()
    }
    for (length, depth, width) in [(4., -0.045, 0.025), (4.3, -0.055, 0.03)] {
        let source = apply(
            &PolyMesh::default(),
            Operation::Game(game::GameOperation::Create {
                surface: game::Surface::Grid {
                    size: [length, 2.],
                    divisions: [6, 1],
                },
                origin: [0.; 3],
                material: 3,
            }),
        );
        let vertices = source.vertices.keys().copied().collect();
        let source = apply(
            &source,
            Operation::Transform {
                vertices,
                matrix: [[0., 0., 1.], [0., 1., 0.], [-1., 0., 0.]],
                offset: [0.; 3],
            },
        );
        let vertices = source.vertices.keys().copied().collect();
        let source = apply(
            &source,
            Operation::Deform {
                vertices,
                deformation: deform::Deformation::Bend {
                    origin: [0.; 3],
                    length,
                    angle_degrees: 160.,
                },
            },
        );
        let faces = source.faces.keys().copied().collect();
        let source = apply(
            &source,
            Operation::InsetSurfaceRegion {
                faces,
                params: inset_surface_region::Params {
                    rings: vec![inset_surface_region::Ring { width: 0.1, depth }],
                },
            },
        );
        let edges = source
            .edges
            .iter()
            .filter_map(|(&id, e)| {
                e.vertices
                    .iter()
                    .all(|v| (-0.92..=-0.88).contains(&source.vertices[v][1]))
                    .then_some(id)
            })
            .collect::<Vec<_>>();
        assert_eq!(edges.len(), 6);
        let source = apply(
            &source,
            Operation::BevelQuadChain {
                edges,
                params: Params {
                    width,
                    profile: vec![[1., 0.], [0.25, 0.25], [0., 1.]],
                },
            },
        );
        assert_eq!(source.faces.len(), 32);
        assert_eq!(
            source
                .faces
                .values()
                .filter(|f| f.vertices.len() == 3)
                .count(),
            4
        );
        let faces = source.faces.keys().copied().collect();
        let divided = apply(&source, Operation::Subdivide { faces });
        validate(&divided).unwrap();
        assert_eq!(divided.faces.len(), 124);
        assert!(divided.faces.values().all(|f| f.vertices.len() == 4));
        assert!(
            divided
                .faces
                .values()
                .filter(|f| f.quad_diagonal == Some(QuadDiagonal::OneThree))
                .count()
                >= 2
        );
        assert_eq!(
            divided.vertices.len() as isize - divided.edges.len() as isize
                + divided.faces.len() as isize,
            1
        );
    }
}
