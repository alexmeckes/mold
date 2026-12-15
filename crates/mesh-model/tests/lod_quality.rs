use mesh_model::{
    game::{
        GameOperation, Surface,
        derived::{self, LodMethod, LodOptions},
    },
    *,
};
fn create(surface: Surface) -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Game(GameOperation::Create {
                surface,
                origin: [0.; 3],
                material: 0,
            }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn options(method: LodMethod) -> LodOptions {
    LodOptions {
        method,
        ..Default::default()
    }
}
fn sphere() -> PolyMesh {
    create(Surface::Icosphere {
        radius: 1.,
        subdivisions: 1,
    })
}
#[test]
fn qem_reduces_curved_mesh_deterministically_with_source_bound() {
    let source = sphere();
    let before = source.clone();
    let lod = derived::simplify_with_options(&source, 60, 0.5, &options(LodMethod::Qem)).unwrap();
    assert!(lod.lod.collapsed_edges > 0, "{lod:?}");
    assert_eq!(lod.lod.actual_triangles, 60);
    assert!(lod.max_cluster_error <= 0.5);
    assert!(lod.reduction_cost.unwrap().is_finite());
    assert!(lod.candidate_attempts <= 4096);
    validate(&lod.lod.mesh).unwrap();
    assert_eq!(
        lod,
        derived::simplify_with_options(&source, 60, 0.5, &options(LodMethod::Qem)).unwrap()
    );
    assert_eq!(source, before);
    let frozen = derived::simplify_with_options(&source, 60, 0., &options(LodMethod::Qem)).unwrap();
    assert_eq!(frozen.lod.collapsed_edges, 0);
    assert_eq!(frozen.max_cluster_error, 0.);
}
#[test]
fn quad_aware_collapses_authored_grid_while_retaining_logical_quads() {
    let source = create(Surface::Grid {
        size: [4.; 2],
        divisions: [6; 2],
    });
    let before = source.clone();
    let quad =
        derived::simplify_with_options(&source, 60, 1., &options(LodMethod::QuadAware)).unwrap();
    let triangle =
        derived::simplify_with_options(&source, 60, 1., &options(LodMethod::Qem)).unwrap();
    assert!(quad.lod.collapsed_edges > 0, "{quad:?}");
    assert_eq!(quad.lod.actual_triangles, 60);
    assert!(quad.logical_quads > triangle.logical_quads);
    assert!(quad.logical_quads > 0);
    for (&id, f) in &quad.lod.mesh.faces {
        assert!(source.faces.contains_key(&id));
        if f.vertices.len() == 4 {
            assert_eq!(source.faces[&id].vertices.len(), 4);
        }
    }
    validate(&quad.lod.mesh).unwrap();
    assert_eq!(
        quad,
        derived::simplify_with_options(&source, 60, 1., &options(LodMethod::QuadAware)).unwrap()
    );
    assert_eq!(source, before);
}
#[test]
fn tetrahedron_link_edges_prevent_topology_destroying_collapses() {
    let mut source =
        collision::hull(&[[0., 0., 0.], [2., 0., 0.], [0., 2., 0.], [0., 0., 2.]]).unwrap();
    // Shared values avoid attribute pins: candidate attempts must reach the
    // topology guards. A tetrahedron meets the common-neighbor count condition,
    // but its vertex links also share an edge, so contracting any edge is invalid.
    for (&id, face) in &mut source.faces {
        face.corner_uvs.fill([0.; 2]);
        source.game_attributes.uv1.insert(id, vec![[0.5; 2]; 3]);
        source
            .game_attributes
            .colors
            .insert(id, vec![[0.25, 0.5, 0.75, 1.]; 3]);
    }
    validate(&source).unwrap();
    let before = source.clone();
    for method in [LodMethod::Qem, LodMethod::QuadAware] {
        let lod = derived::simplify_with_options(&source, 2, 10., &options(method)).unwrap();
        assert!(lod.candidate_attempts > 0);
        assert_eq!(lod.lod.collapsed_edges, 0);
        assert_eq!(lod.lod.actual_triangles, 4);
        assert!(!lod.lod.target_reached);
        assert_eq!(lod.lod.termination, "protected_or_error_limit");
        assert_eq!(lod.max_cluster_error, 0.);
        assert_eq!(lod.lod.mesh, before);
        assert_eq!(source, before);
    }
}
#[test]
fn extended_channels_and_protected_vertices_survive() {
    let mut source = sphere();
    for (&id, f) in &source.faces {
        source.game_attributes.uv1.insert(
            id,
            f.vertices
                .iter()
                .map(|v| [source.vertices[v][0], source.vertices[v][1]])
                .collect(),
        );
        source.game_attributes.colors.insert(
            id,
            f.vertices
                .iter()
                .map(|v| [(source.vertices[v][2] + 1.) * 0.5, 0.25, 0.5, 1.])
                .collect(),
        );
    }
    let protected = *source.edges.keys().next().unwrap();
    source.edges.get_mut(&protected).unwrap().seam = true;
    let ends = source.edges[&protected].vertices;
    let lod = derived::simplify_with_options(&source, 60, 0.5, &options(LodMethod::Qem)).unwrap();
    for v in ends {
        assert_eq!(lod.lod.mesh.vertices[&v], source.vertices[&v]);
    }
    assert!(lod.lod.mesh.edges[&protected].seam);
    assert_eq!(
        lod.lod.mesh.game_attributes.colors.len(),
        lod.lod.mesh.faces.len()
    );
    assert_eq!(
        lod.lod.mesh.game_attributes.uv1.len(),
        lod.lod.mesh.faces.len()
    );
    validate(&lod.lod.mesh).unwrap();
    assert_eq!(source.game_attributes.colors.len(), source.faces.len());
}
#[test]
fn wrapper_is_compatible_and_options_are_checked() {
    let source = sphere();
    let legacy = derived::simplify(&source, 60, 0.5).unwrap();
    let selected =
        derived::simplify_with_options(&source, 60, 0.5, &LodOptions::default()).unwrap();
    assert_eq!(
        serde_json::from_str::<derived::QualityLod>(&serde_json::to_string(&selected).unwrap())
            .unwrap(),
        selected
    );
    assert_eq!(selected.lod, legacy);
    assert_eq!(selected.reduction_cost, None);
    let invalid = LodOptions {
        attribute_weight: f64::NAN,
        ..options(LodMethod::Qem)
    };
    assert!(derived::simplify_with_options(&source, 60, 0.5, &invalid).is_err());
    assert!(
        derived::lod_chain_with_options(&source, &[40, 60], 0.5, &options(LodMethod::Qem)).is_err()
    );
    assert!(
        derived::simplify_with_options(&source, 0, 0.5, &options(LodMethod::QuadAware)).is_err()
    );
    let chain =
        derived::lod_chain_with_options(&source, &[70, 60], 0.5, &options(LodMethod::Qem)).unwrap();
    assert_eq!(
        chain[1],
        derived::simplify_with_options(&source, 60, 0.5, &options(LodMethod::Qem)).unwrap()
    );
}
#[test]
fn attribute_variance_changes_cost_without_losing_channels() {
    let mut source = sphere();
    let no_attributes = LodOptions {
        attribute_weight: 0.,
        ..options(LodMethod::Qem)
    };
    let first = derived::simplify_with_options(&source, 78, 0.5, &no_attributes).unwrap();
    let removed = *source
        .vertices
        .keys()
        .find(|v| !first.lod.mesh.vertices.contains_key(v))
        .unwrap();
    // Put a continuous per-vertex color gradient exactly across the otherwise
    // preferred edge; alternative equal-geometry edges have zero color variance.
    for (&id, f) in &source.faces {
        source.game_attributes.colors.insert(
            id,
            f.vertices
                .iter()
                .map(|&v| [if v == removed { 1. } else { 0. }, 0., 0., 1.])
                .collect(),
        );
    }
    let attributes = LodOptions {
        attribute_weight: 100.,
        ..options(LodMethod::Qem)
    };
    let a = derived::simplify_with_options(&source, 78, 0.5, &no_attributes).unwrap();
    let b = derived::simplify_with_options(&source, 78, 0.5, &attributes).unwrap();
    assert_eq!(a.lod.collapsed_edges, 1);
    assert_eq!(b.lod.collapsed_edges, 1);
    assert_ne!(a.lod.mesh, b.lod.mesh);
    assert!(b.reduction_cost.unwrap() > 0.);
    assert_eq!(
        b.lod.mesh.game_attributes.colors.len(),
        b.lod.mesh.faces.len()
    );
    // Source retains every authored corner value.
    assert_eq!(source.game_attributes.colors.len(), 80);
}
#[test]
fn one_collapse_uses_source_planes_and_reports_actual_source_displacement() {
    let source = sphere();
    let settings = LodOptions {
        attribute_weight: 0.,
        ..options(LodMethod::Qem)
    };
    let lod = derived::simplify_with_options(&source, 78, 0.5, &settings).unwrap();
    assert_eq!(lod.lod.collapsed_edges, 1);
    let removed = *source
        .vertices
        .keys()
        .find(|v| !lod.lod.mesh.vertices.contains_key(v))
        .unwrap();
    let (&survivor, &position) = lod
        .lod
        .mesh
        .vertices
        .iter()
        .find(|(v, p)| source.vertices[v] != **p)
        .unwrap();
    let distance = |a: [f32; 3], b: [f32; 3]| {
        (0..3)
            .map(|k| (f64::from(a[k]) - f64::from(b[k])).powi(2))
            .sum::<f64>()
            .sqrt()
    };
    let error = distance(position, source.vertices[&removed])
        .max(distance(position, source.vertices[&survivor]));
    assert!((error - lod.max_cluster_error).abs() < 1e-12);
    let midpoint = std::array::from_fn(|k| {
        source.vertices[&removed][k] * 0.5 + source.vertices[&survivor][k] * 0.5
    });
    let cross = |a: [f64; 3], b: [f64; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let score = |point: [f32; 3]| {
        source
            .faces
            .values()
            .map(|f| {
                let multiplicity = usize::from(f.vertices.contains(&removed))
                    + usize::from(f.vertices.contains(&survivor));
                let p = f
                    .vertices
                    .iter()
                    .map(|v| source.vertices[v])
                    .collect::<Vec<_>>();
                let normal = cross(
                    std::array::from_fn(|k| f64::from(p[1][k]) - f64::from(p[0][k])),
                    std::array::from_fn(|k| f64::from(p[2][k]) - f64::from(p[0][k])),
                );
                let length = normal.iter().map(|x| x * x).sum::<f64>().sqrt();
                let signed = (0..3)
                    .map(|k| normal[k] * (f64::from(point[k]) - f64::from(p[0][k])) / length)
                    .sum::<f64>();
                multiplicity as f64 * length * 0.5 * signed * signed
            })
            .sum::<f64>()
    };
    assert!(score(position) <= score(midpoint) + 1e-10);
    assert!(score(position) < score(midpoint));
}

#[test]
fn source_validation_and_copy_allocation_keep_their_rejection_order() {
    let invalid_source = PolyMesh {
        next_id: 0,
        ..Default::default()
    };
    let source_error = validate(&invalid_source).unwrap_err().to_string();
    for method in [LodMethod::Midpoint, LodMethod::Qem, LodMethod::QuadAware] {
        assert_eq!(
            derived::simplify_with_options(&invalid_source, 0, -1., &options(method))
                .unwrap_err()
                .to_string(),
            source_error
        );
    }
    let invalid_options = LodOptions {
        attribute_weight: -1.,
        ..options(LodMethod::Qem)
    };
    assert_eq!(
        derived::simplify_with_options(&invalid_source, 0, -1., &invalid_options)
            .unwrap_err()
            .to_string(),
        "invalid model: LOD weights must be finite in 0..1e12; near_equal_relative in 0..1"
    );

    // Disconnected, separated triangles give 2052 valid vertices while keeping
    // geometric contact work small. Isolated vertices would be invalid sources.
    let mut over_budget = PolyMesh::default();
    for i in 0..684_u64 {
        let base = 7 * i + 1;
        let vertices = [VertexId(base), VertexId(base + 1), VertexId(base + 2)];
        let x = 2. * i as f32;
        over_budget.vertices.extend(vertices.into_iter().zip([
            [x, 0., 0.],
            [x + 1., 0., 0.],
            [x, 1., 0.],
        ]));
        over_budget.faces.insert(
            FaceId(base + 3),
            PolyFace {
                vertices: vertices.to_vec(),
                corner_uvs: vec![[0.; 2]; 3],
                material: 0,
                shading: FaceShading::Flat,
                quad_diagonal: None,
                hole_starts: vec![],
                hole_names: vec![],
            },
        );
        for k in 0..3 {
            over_budget.edges.insert(
                EdgeId(base + 4 + k as u64),
                PolyEdge {
                    vertices: [vertices[k], vertices[(k + 1) % 3]],
                    seam: false,
                    crease: 0.,
                },
            );
        }
        over_budget.next_id = base + 7;
    }
    validate(&over_budget).unwrap();
    for method in [LodMethod::Qem, LodMethod::QuadAware] {
        assert_eq!(
            derived::simplify_with_options(&over_budget, 0, 0., &options(method))
                .unwrap_err()
                .to_string(),
            "invalid model: simplify needs target >0, finite nonnegative error, <=2048 vertices/4096 faces"
        );
    }

    let mut source = create(Surface::Grid {
        size: [2.; 2],
        divisions: [1; 2],
    });
    for next_id in [u64::MAX - 1, u64::MAX] {
        source.next_id = next_id;
        validate(&source).unwrap();
        let before = source.clone();
        // The copied quad needs both an extra face ID and a diagonal edge ID.
        // This allocation still precedes target==0, even when quad-aware mode
        // will ultimately use the authored polygon instead of that copy.
        for method in [LodMethod::Qem, LodMethod::QuadAware] {
            for target in [0, 2] {
                assert_eq!(
                    derived::simplify_with_options(&source, target, 0., &options(method))
                        .unwrap_err()
                        .to_string(),
                    "invalid model: ID space exhausted"
                );
                assert_eq!(source, before);
            }
        }
    }
}

#[test]
fn folded_quad_preparation_preserves_authored_triangles_and_corner_fields() {
    let mut source = create(Surface::Grid {
        size: [2.; 2],
        divisions: [1; 2],
    });
    let id = *source.faces.keys().next().unwrap();
    let vertices = source.faces[&id].vertices.clone();
    source.vertices.get_mut(&vertices[2]).unwrap()[2] = 0.5;
    let f = source.faces.get_mut(&id).unwrap();
    f.quad_diagonal = Some(QuadDiagonal::OneThree);
    f.material = 7;
    f.shading = FaceShading::Smooth;
    f.corner_uvs = vec![[0.1, 0.2], [0.3, 0.4], [0.5, 0.6], [0.7, 0.8]];
    source
        .game_attributes
        .uv1
        .insert(id, vec![[1., 2.], [3., 4.], [5., 6.], [7., 8.]]);
    source.game_attributes.colors.insert(
        id,
        vec![
            [1., 0., 0., 1.],
            [0., 1., 0., 1.],
            [0., 0., 1., 1.],
            [1.; 4],
        ],
    );
    for e in source.edges.values_mut() {
        e.seam = true;
        e.crease = 0.5;
    }
    validate(&source).unwrap();
    let before = source.clone();
    let legacy = derived::simplify(&source, 2, 0.).unwrap();
    let midpoint =
        derived::simplify_with_options(&source, 2, 0., &options(LodMethod::Midpoint)).unwrap();
    let qem = derived::simplify_with_options(&source, 2, 0., &options(LodMethod::Qem)).unwrap();
    assert_eq!(midpoint.lod, legacy);
    assert_eq!(qem.lod, legacy);
    assert_eq!(qem.candidate_attempts, 0);
    assert_eq!(qem.max_cluster_error, 0.);
    let triangles = [[0, 1, 3], [1, 2, 3]];
    let expected_id = FaceId(source.next_id);
    assert_eq!(qem.lod.mesh.next_id, source.next_id + 2);
    for (face, corners) in [id, expected_id].into_iter().zip(triangles) {
        let f = &qem.lod.mesh.faces[&face];
        assert_eq!(f.vertices, corners.map(|i| vertices[i]));
        assert_eq!(
            f.corner_uvs,
            corners.map(|i| source.faces[&id].corner_uvs[i])
        );
        assert_eq!(f.material, 7);
        assert_eq!(f.shading, FaceShading::Smooth);
        assert_eq!(f.quad_diagonal, None);
        assert_eq!(
            qem.lod.mesh.game_attributes.uv1[&face],
            corners.map(|i| source.game_attributes.uv1[&id][i])
        );
        assert_eq!(
            qem.lod.mesh.game_attributes.colors[&face],
            corners.map(|i| source.game_attributes.colors[&id][i])
        );
    }
    for (&edge, metadata) in &source.edges {
        assert_eq!(&qem.lod.mesh.edges[&edge], metadata);
    }
    let quad =
        derived::simplify_with_options(&source, 2, 0., &options(LodMethod::QuadAware)).unwrap();
    assert_eq!(quad.lod.mesh, before);
    assert_eq!(quad.logical_quads, 1);
    assert_eq!(source, before);

    // An already triangulated mesh requires no new IDs for preparation.
    let mut exhausted_triangles = legacy.mesh;
    exhausted_triangles.next_id = u64::MAX;
    for method in [LodMethod::Qem, LodMethod::QuadAware] {
        let lod =
            derived::simplify_with_options(&exhausted_triangles, 2, 0., &options(method)).unwrap();
        assert_eq!(lod.lod.mesh, exhausted_triangles);
    }
}

#[test]
fn holed_source_preparation_keeps_the_qem_surface_and_quad_aware_boundary() {
    use mesh_model::profile::{Profile, ProfileHole, ProfileShape};
    let source = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Profile {
                profile: Profile {
                    outer: ProfileShape::Rectangle {
                        center: [0.; 2],
                        size: [4.; 2],
                    },
                    holes: vec![ProfileHole {
                        name: "opening".into(),
                        shape: ProfileShape::Rectangle {
                            center: [0.; 2],
                            size: [2.; 2],
                        },
                    }],
                },
            }),
        )
        .unwrap(),
    )
    .unwrap();
    let before = source.clone();
    let legacy = derived::simplify(&source, 8, 0.).unwrap();
    let qem = derived::simplify_with_options(&source, 8, 0., &options(LodMethod::Qem)).unwrap();
    assert_eq!(qem.lod, legacy);
    assert_eq!(qem.lod.actual_triangles, 8);
    assert_eq!(qem.candidate_attempts, 0);
    // Triangles cover the 4x4 outer area minus the 2x2 void, preserving holes
    // through physical triangulation rather than retaining logical hole names.
    let area: f64 = qem
        .lod
        .mesh
        .faces
        .values()
        .map(|f| {
            let p = f
                .vertices
                .iter()
                .map(|v| qem.lod.mesh.vertices[v])
                .collect::<Vec<_>>();
            let cross = f64::from(p[1][0] - p[0][0]) * f64::from(p[2][1] - p[0][1])
                - f64::from(p[1][1] - p[0][1]) * f64::from(p[2][0] - p[0][0]);
            cross * 0.5
        })
        .sum();
    assert_eq!(area, 12.);
    assert_eq!(
        derived::simplify_with_options(&source, 0, 0., &options(LodMethod::QuadAware))
            .unwrap_err()
            .to_string(),
        "invalid model: simplify needs target >0"
    );
    assert_eq!(
        derived::simplify_with_options(&source, 8, 0., &options(LodMethod::QuadAware))
            .unwrap_err()
            .to_string(),
        "unsupported operation: quad-aware LOD accepts unholed triangles and logical quads only"
    );
    assert_eq!(source, before);
}

#[test]
fn attributed_lod_chains_equal_independent_levels_in_every_field() {
    for (mut source, targets) in [
        (sphere(), [78, 76, 74]),
        (
            create(Surface::Grid {
                size: [4.; 2],
                divisions: [6; 2],
            }),
            [70, 68, 66],
        ),
    ] {
        // Continuous authored channels allow real collapses while exercising
        // channel interpolation, retained fields and immutable source samples.
        for (&id, face) in &mut source.faces {
            face.material = 7;
            face.shading = FaceShading::Smooth;
            face.corner_uvs = face
                .vertices
                .iter()
                .map(|v| [source.vertices[v][0], source.vertices[v][1]])
                .collect();
            source.game_attributes.uv1.insert(
                id,
                face.vertices
                    .iter()
                    .map(|v| [source.vertices[v][1], source.vertices[v][2]])
                    .collect(),
            );
            source.game_attributes.colors.insert(
                id,
                face.vertices
                    .iter()
                    .map(|v| [0.25, 0.5, (source.vertices[v][2] + 1.) * 0.5, 1.])
                    .collect(),
            );
        }
        let protected = *source.edges.keys().next().unwrap();
        source.edges.get_mut(&protected).unwrap().seam = true;
        source.edges.get_mut(&protected).unwrap().crease = 0.5;
        validate(&source).unwrap();
        let before = source.clone();
        for method in [LodMethod::Midpoint, LodMethod::Qem, LodMethod::QuadAware] {
            let settings = LodOptions {
                attribute_weight: 0.25,
                feature_weight: 2.,
                near_equal_relative: 1e-5,
                ..options(method)
            };
            let chain = derived::lod_chain_with_options(&source, &targets, 1., &settings).unwrap();
            let independent: Vec<_> = targets
                .iter()
                .map(|&target| {
                    derived::simplify_with_options(&source, target, 1., &settings).unwrap()
                })
                .collect();
            // QualityLod equality includes the entire mesh, all corner channels,
            // generated IDs, termination, objective, error and work counters.
            assert_eq!(chain, independent, "{method:?}");
            assert_eq!(
                derived::lod_chain_with_options(&source, &targets[..1], 1., &settings).unwrap(),
                independent[..1],
                "single level {method:?}"
            );
            assert!(chain.iter().all(|lod| lod.lod.collapsed_edges > 0));
            for lod in chain {
                assert_eq!(
                    lod.lod.mesh.game_attributes.uv1.len(),
                    lod.lod.mesh.faces.len()
                );
                assert_eq!(
                    lod.lod.mesh.game_attributes.colors.len(),
                    lod.lod.mesh.faces.len()
                );
                assert_eq!(lod.lod.mesh.edges[&protected], source.edges[&protected]);
            }
            assert_eq!(source, before);
        }
    }
}

#[test]
fn chain_outputs_and_subsequent_sources_have_independent_owned_state() {
    let mut source = sphere();
    for (&id, face) in &source.faces {
        source
            .game_attributes
            .colors
            .insert(id, vec![[0.25, 0.5, 0.75, 1.]; face.vertices.len()]);
        source
            .game_attributes
            .uv1
            .insert(id, vec![[0.5; 2]; face.vertices.len()]);
    }
    let before = source.clone();
    let settings = options(LodMethod::Qem);
    let mut chain = derived::lod_chain_with_options(&source, &[78, 76], 1., &settings).unwrap();
    let expected = chain.clone();
    let first = &mut chain[0];
    first.lod.mesh.vertices.values_mut().next().unwrap()[0] += 10.;
    let face = first.lod.mesh.faces.values_mut().next().unwrap();
    face.material = 99;
    face.corner_uvs[0] = [123.; 2];
    first.lod.mesh.game_attributes.colors.clear();
    first.candidate_attempts = usize::MAX;
    assert_ne!(chain[0], expected[0]);
    assert_eq!(chain[1], expected[1]);
    assert_eq!(source, before);
    assert_eq!(
        derived::lod_chain_with_options(&source, &[78, 76], 1., &settings).unwrap(),
        expected
    );

    // A separate call must prepare the current source rather than retain a
    // process-wide cache from its previous contents or address.
    for face in source.faces.values_mut() {
        face.material = 19;
    }
    let changed = derived::lod_chain_with_options(&source, &[78, 76], 1., &settings).unwrap();
    for (lod, target) in changed.iter().zip([78, 76]) {
        assert_eq!(
            *lod,
            derived::simplify_with_options(&source, target, 1., &settings).unwrap()
        );
        assert!(lod.lod.mesh.faces.values().all(|face| face.material == 19));
    }
    assert_ne!(changed, expected);
    assert_eq!(chain[1], expected[1]);
}

#[test]
fn chain_validation_retains_shape_options_source_and_per_level_precedence() {
    let invalid_source = PolyMesh {
        next_id: 0,
        ..Default::default()
    };
    let invalid_options = LodOptions {
        attribute_weight: -1.,
        ..options(LodMethod::Qem)
    };
    for targets in [&[][..], &[2, 2], &[1, 2], &[9, 8, 7, 6, 5, 4, 3, 2, 1]] {
        assert_eq!(
            derived::lod_chain_with_options(&invalid_source, targets, -1., &invalid_options)
                .unwrap_err()
                .to_string(),
            "invalid model: LOD targets must be 1..8 strictly decreasing counts"
        );
    }
    assert_eq!(
        derived::lod_chain_with_options(&invalid_source, &[2, 0], -1., &invalid_options)
            .unwrap_err()
            .to_string(),
        derived::simplify_with_options(&invalid_source, 2, -1., &invalid_options)
            .unwrap_err()
            .to_string()
    );
    let source_error = validate(&invalid_source).unwrap_err().to_string();
    let mut quad = create(Surface::Grid {
        size: [2.; 2],
        divisions: [1; 2],
    });
    for method in [LodMethod::Midpoint, LodMethod::Qem, LodMethod::QuadAware] {
        let settings = options(method);
        assert_eq!(
            derived::lod_chain_with_options(&invalid_source, &[2, 0], -1., &settings)
                .unwrap_err()
                .to_string(),
            source_error
        );
        for targets in [&[0][..], &[2, 0]] {
            assert_eq!(
                derived::lod_chain_with_options(&quad, targets, 0., &settings)
                    .unwrap_err()
                    .to_string(),
                derived::simplify_with_options(&quad, 0, 0., &settings)
                    .unwrap_err()
                    .to_string()
            );
        }
    }
    quad.next_id = u64::MAX;
    for method in [LodMethod::Qem, LodMethod::QuadAware] {
        assert_eq!(
            derived::lod_chain_with_options(&quad, &[2, 0], 0., &options(method))
                .unwrap_err()
                .to_string(),
            "invalid model: ID space exhausted"
        );
    }

    let holed = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Profile {
                profile: Profile {
                    outer: ProfileShape::Rectangle {
                        center: [0.; 2],
                        size: [4.; 2],
                    },
                    holes: vec![ProfileHole {
                        name: "opening".into(),
                        shape: ProfileShape::Rectangle {
                            center: [0.; 2],
                            size: [2.; 2],
                        },
                    }],
                },
            }),
        )
        .unwrap(),
    )
    .unwrap();
    let before = holed.clone();
    for (targets, expected) in [
        (&[0][..], "invalid model: simplify needs target >0"),
        (
            &[8, 0][..],
            "unsupported operation: quad-aware LOD accepts unholed triangles and logical quads only",
        ),
    ] {
        assert_eq!(
            derived::lod_chain_with_options(&holed, targets, 0., &options(LodMethod::QuadAware))
                .unwrap_err()
                .to_string(),
            expected
        );
        assert_eq!(holed, before);
    }
}
