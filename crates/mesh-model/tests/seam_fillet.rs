use mesh_model::*;

fn authored_cube() -> PolyMesh {
    let mut m = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap();
    for (&id, f) in &mut m.faces {
        f.material = id.0 as u32;
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| {
                let p = m.vertices[v];
                [p[0] + 2. * p[1] + 3. * p[2], p[0] - p[1] + p[2]]
            })
            .collect();
        m.game_attributes.uv1.insert(
            id,
            f.corner_uvs
                .iter()
                .map(|p| [p[0] + 10., p[1] - 3.])
                .collect(),
        );
        m.game_attributes.colors.insert(
            id,
            f.vertices
                .iter()
                .map(|v| {
                    let p = m.vertices[v];
                    [
                        (p[0] + 1.) / 4. + id.0 as f32 * 0.001,
                        (p[1] + 1.) / 4.,
                        (p[2] + 1.) / 4.,
                        1.,
                    ]
                })
                .collect(),
        );
    }
    for e in m.edges.values_mut() {
        e.seam = true;
    }
    m
}

fn verify(network: bool) {
    let source = authored_cube();
    let edges = if network {
        source.edges.keys().copied().collect()
    } else {
        vec![*source.edges.keys().next().unwrap()]
    };
    let op = if network {
        Operation::FilletNetwork {
            edges,
            radius: 0.2,
            segments: 4,
        }
    } else {
        Operation::FilletEdges {
            edges,
            radius: 0.2,
            segments: 4,
        }
    };
    let p = plan(&source, &op).unwrap();
    let out = evaluate_reference(&p).unwrap();
    validate(&out).unwrap();
    for (&id, f) in &out.faces {
        assert_eq!(out.game_attributes.uv1[&id].len(), f.vertices.len());
        assert_eq!(out.game_attributes.colors[&id].len(), f.vertices.len());
        if let Some(sf) = source.faces.get(&id) {
            assert_eq!(f.material, sf.material);
            for (i, v) in f.vertices.iter().enumerate() {
                let x = out.vertices[v];
                let expected = [x[0] + 2. * x[1] + 3. * x[2], x[0] - x[1] + x[2]];
                for (actual, expected) in f.corner_uvs[i].iter().zip(expected) {
                    assert!((actual - expected).abs() < 2e-5);
                }
                let uv1 = out.game_attributes.uv1[&id][i];
                assert!((uv1[0] - expected[0] - 10.).abs() < 2e-5);
                assert!((uv1[1] - expected[1] + 3.).abs() < 2e-5);
                let color = out.game_attributes.colors[&id][i];
                for k in 0..3 {
                    let expected = (x[k] + 1.) / 4. + if k == 0 { id.0 as f32 * 0.001 } else { 0. };
                    assert!((color[k] - expected).abs() < 2e-5);
                }
            }
        } else {
            assert_eq!(out.game_attributes.uv1[&id], f.corner_uvs);
            let owner = p.provenance[&id].iter().min().unwrap();
            assert_eq!(f.material, source.faces[owner].material);
            for (&v, color) in f.vertices.iter().zip(&out.game_attributes.colors[&id]) {
                let x = out.vertices[&v];
                let sf = &source.faces[owner];
                let closest = sf
                    .vertices
                    .iter()
                    .enumerate()
                    .min_by(|(_, a), (_, b)| {
                        let distance = |v: &&VertexId| {
                            (0..3)
                                .map(|k| (source.vertices[*v][k] - x[k]).powi(2))
                                .sum::<f32>()
                        };
                        distance(a).total_cmp(&distance(b))
                    })
                    .unwrap()
                    .0;
                assert_eq!(*color, source.game_attributes.colors[owner][closest]);
            }
            assert!(
                f.corner_uvs
                    .iter()
                    .flatten()
                    .all(|x| (0. ..=1.).contains(x))
            );
        }
    }
    let mut incidence = std::collections::BTreeMap::new();
    for f in out.faces.values() {
        for (i, j) in f.boundary_corner_pairs().unwrap() {
            let mut pair = [f.vertices[i], f.vertices[j]];
            pair.sort();
            *incidence.entry(pair).or_insert(0) += 1;
        }
    }
    assert!(incidence.values().all(|&n| n == 2));
    for edge in out.edges.values() {
        let charts = out
            .faces
            .iter()
            .filter(|(_, f)| {
                f.boundary_corner_pairs().unwrap().iter().any(|&(i, j)| {
                    let mut pair = [f.vertices[i], f.vertices[j]];
                    pair.sort();
                    let mut target = edge.vertices;
                    target.sort();
                    pair == target
                })
            })
            .map(|(&id, _)| p.provenance.get(&id).cloned().unwrap_or_else(|| vec![id]))
            .collect::<Vec<_>>();
        if charts.iter().any(|p| p.len() > 1) && charts.windows(2).any(|p| p[0] != p[1]) {
            assert!(edge.seam, "generated chart boundary must be explicit");
        }
    }
}

#[test]
fn partial_fillet_retains_authored_charts_and_end_plane_fields() {
    verify(false);
}
#[test]
fn full_fillet_retains_authored_charts_and_bounded_corner_charts() {
    verify(true);
}
#[test]
fn generated_fillet_rejects_partial_optional_channels() {
    for network in [false, true] {
        for uv1 in [false, true] {
            let mut m = authored_cube();
            let fid = *m.faces.keys().next().unwrap();
            if uv1 {
                m.game_attributes.uv1.remove(&fid);
            } else {
                m.game_attributes.colors.remove(&fid);
            }
            let edges = if network {
                m.edges.keys().copied().collect()
            } else {
                vec![
                    m.edges
                        .iter()
                        .find(|(_, e)| {
                            e.vertices
                                .iter()
                                .all(|v| m.faces[&fid].vertices.contains(v))
                        })
                        .map(|(&id, _)| id)
                        .unwrap(),
                ]
            };
            let op = if network {
                Operation::FilletNetwork {
                    edges,
                    radius: 0.2,
                    segments: 3,
                }
            } else {
                Operation::FilletEdges {
                    edges,
                    radius: 0.2,
                    segments: 3,
                }
            };
            assert!(plan(&m, &op).is_err());
        }
    }
}

#[test]
fn partial_fillet_preserves_untouched_edges_and_ignores_remote_seams() {
    let mut m = authored_cube();
    m.game_attributes = Default::default();
    for e in m.edges.values_mut() {
        e.seam = false;
    }
    let selected = *m.edges.keys().next().unwrap();
    let endpoints = m.edges[&selected].vertices;
    let untouched = m
        .edges
        .iter()
        .filter(|(_, e)| e.vertices.iter().all(|v| !endpoints.contains(v)))
        .map(|(&id, e)| (id, e.clone()))
        .collect::<Vec<_>>();
    let op = Operation::FilletEdges {
        edges: vec![selected],
        radius: 0.2,
        segments: 4,
    };
    let baseline = plan(&m, &op).unwrap();
    let remote = m.clone();
    for (&id, p) in &remote.vertices {
        m.vertices
            .insert(VertexId(id.0 + 1000), [p[0] + 10., p[1], p[2]]);
    }
    for (&id, f) in &remote.faces {
        let mut f = f.clone();
        for v in &mut f.vertices {
            v.0 += 1000;
        }
        m.faces.insert(FaceId(id.0 + 1000), f);
    }
    for (&id, e) in &remote.edges {
        let mut e = e.clone();
        for v in &mut e.vertices {
            v.0 += 1000;
        }
        e.seam = true;
        m.edges.insert(EdgeId(id.0 + 1000), e);
    }
    m.next_id += 1000;
    let p = plan(&m, &op).unwrap();
    let out = evaluate_reference(&p).unwrap();
    for (id, edge) in untouched {
        assert_eq!(out.edges[&id], edge);
    }
    for id in remote.edges.keys() {
        assert_eq!(
            out.edges[&EdgeId(id.0 + 1000)],
            m.edges[&EdgeId(id.0 + 1000)]
        );
    }
    for (a, b) in baseline.output_roles["fillet_faces"]
        .iter()
        .zip(&p.output_roles["fillet_faces"])
    {
        assert_eq!(
            baseline.topology.faces[a].corner_uvs,
            p.topology.faces[b].corner_uvs
        );
    }
}
