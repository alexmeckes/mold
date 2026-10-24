use mesh_model::{quad_chain_stations::*, *};

fn grid() -> (PolyMesh, Vec<EdgeId>) {
    let mut text = String::new();
    for y in 0..4 {
        for x in 0..5 {
            text.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for y in 0..3 {
        for x in 0..4 {
            let a = y * 5 + x + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 6, a + 5));
        }
    }
    let mut mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for (&id, f) in &mut mesh.faces {
        f.material = 7;
        f.shading = FaceShading::Smooth;
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| {
                let p = mesh.vertices[v];
                [p[0], p[1]]
            })
            .collect();
        mesh.game_attributes.uv1.insert(id, f.corner_uvs.clone());
        mesh.game_attributes.colors.insert(
            id,
            f.vertices
                .iter()
                .map(|v| {
                    let p = mesh.vertices[v];
                    [p[0] / 4., p[1] / 3., 0.5, 1.]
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
                .all(|v| mesh.vertices[v][0] == 2.)
                .then_some(id)
        })
        .collect();
    for e in mesh.edges.values_mut() {
        if e.vertices
            .iter()
            .all(|v| mesh.vertices[v][1] == 0. || mesh.vertices[v][1] == 1.)
        {
            e.seam = true;
            e.crease = 0.7;
        }
    }
    (mesh, edges)
}
#[test]
fn inserts_real_stations_and_conforming_attached_quads_with_fields() {
    let (source, edges) = grid();
    let plan = build(
        &source,
        &edges,
        &Params {
            distances: vec![0.25, 0.75, 1.5],
        },
    )
    .unwrap();
    let mesh = &plan.topology;
    validate(mesh).unwrap();
    assert_eq!(mesh.faces.len(), 24);
    assert_eq!(mesh.vertices.len(), 35);
    assert_eq!(plan.edge_roles["chain"].len(), 6);
    for (s, y) in [0.25, 0.75, 1.5].iter().enumerate() {
        let v = plan.vertex_roles[&format!("station_{s}")][0];
        assert!(!source.vertices.contains_key(&v));
        assert_eq!(mesh.vertices[&v], [2., *y, 0.]);
        assert_eq!(plan.edge_roles[&format!("cross_section_{s}")].len(), 4);
    }
    for (v, p) in &source.vertices {
        assert_eq!(mesh.vertices[v], *p);
    }
    for (&id, f) in &mesh.faces {
        assert_eq!(f.vertices.len(), 4);
        assert_eq!(f.material, 7);
        assert_eq!(f.shading, FaceShading::Smooth);
        for (j, v) in f.vertices.iter().enumerate() {
            let p = mesh.vertices[v];
            assert_eq!(f.corner_uvs[j], [p[0], p[1]]);
            assert_eq!(mesh.game_attributes.uv1[&id][j], [p[0], p[1]]);
            assert_eq!(
                mesh.game_attributes.colors[&id][j],
                [p[0] / 4., p[1] / 3., 0.5, 1.]
            );
        }
    }
    for e in mesh.edges.values() {
        let p = e.vertices.map(|v| mesh.vertices[&v]);
        if p.iter().all(|p| p[0] == 2. && p[1] <= 1.) {
            assert!(e.seam);
            assert_eq!(e.crease, 0.7);
        }
    }
    // Every generated cut edge is shared: there are no hanging-node seams.
    for ids in plan
        .edge_roles
        .iter()
        .filter(|(role, _)| role.starts_with("cross_section"))
        .map(|(_, ids)| ids)
    {
        for e in ids {
            let pair = mesh.edges[e].vertices;
            assert_eq!(
                mesh.faces
                    .values()
                    .filter(|f| f.vertices.contains(&pair[0]) && f.vertices.contains(&pair[1]))
                    .count(),
                2
            );
        }
    }
}
#[test]
fn invalid_station_and_warped_propagation_leave_source_unchanged() {
    let (mut source, edges) = grid();
    let original = source.clone();
    for distances in [vec![1.], vec![0.5, 0.5], vec![3.], vec![f64::NAN]] {
        assert!(build(&source, &edges, &Params { distances }).is_err());
        assert_eq!(source, original);
    }
    let v = *source.vertices.keys().next().unwrap();
    source.vertices.get_mut(&v).unwrap()[2] = 0.2;
    assert!(
        build(
            &source,
            &edges,
            &Params {
                distances: vec![0.5]
            }
        )
        .is_err()
    );
}

#[test]
fn unresolved_attribute_cancellation_rejects_atomically() {
    let (mut source, edges) = grid();
    for face in source.faces.values_mut() {
        for (i, v) in face.vertices.iter().enumerate() {
            face.corner_uvs[i][0] = if source.vertices[v][1] == 0. { -1. } else { 1. };
        }
    }
    let original = source.clone();
    let error = build(
        &source,
        &edges,
        &Params {
            distances: vec![0.500000000001],
        },
    )
    .unwrap_err();
    assert!(error.to_string().contains("cancellation"), "{error}");
    assert_eq!(source, original);
}

#[test]
fn station_references_drive_controlled_widths_on_inserted_chain() {
    let (mut source, edges) = grid();
    for p in source.vertices.values_mut() {
        p[2] = -(p[0] - 2.).abs();
    }
    // Keep the selected chain unmarked so it can become a bevel chain.
    for edge in source.edges.values_mut() {
        edge.seam = false;
        edge.crease = 0.;
    }
    let stations = build(
        &source,
        &edges,
        &Params {
            distances: vec![0.5, 1.5, 2.5],
        },
    )
    .unwrap();
    let chain = &stations.vertex_roles["chain"];
    let width_stations = [
        chain[0],
        stations.vertex_roles["station_0"][0],
        stations.vertex_roles["station_1"][0],
        stations.vertex_roles["station_2"][0],
        *chain.last().unwrap(),
    ];
    use mesh_model::controlled_quad_bevel::{
        EndControl, Interpolation, StationAnchor, WidthControl, WidthStation,
    };
    let params = mesh_model::controlled_quad_bevel::Params {
        width: WidthControl::Stations {
            interpolation: Interpolation::Linear,
            stations: width_stations
                .iter()
                .map(|&vertex| WidthStation {
                    anchor: StationAnchor::Vertex { vertex },
                    width: 0.1,
                })
                .collect(),
        },
        profile: vec![[1., 0.], [0.25, 0.25], [0., 1.]],
        ends: EndControl::QuadTransition {
            start_length: 0.5,
            end_length: 0.5,
        },
    };
    let result = mesh_model::controlled_quad_bevel::build(
        &stations.topology,
        &stations.edge_roles["chain"],
        &params,
    )
    .unwrap();
    validate(&result.topology).unwrap();
    assert!(
        result
            .topology
            .faces
            .values()
            .all(|f| f.vertices.len() == 4)
    );
    assert!(!result.vertex_roles["width_stations"].is_empty());
}
