use mesh_model::*;

fn cube() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn uv(id: FaceId, p: [f32; 3]) -> [f32; 2] {
    [
        10. * id.0 as f32 + p[0] + 2. * p[1] + 3. * p[2],
        -(id.0 as f32) + 0.3 * p[0] + 4. * p[1] - p[2],
    ]
}
fn color(id: FaceId, p: [f32; 3]) -> [f32; 4] {
    [
        id.0 as f32 / 100. + p[0] * 0.01,
        0.3 + p[1] * 0.02,
        0.5 + p[2] * 0.03,
        0.9 + p[2] * 0.01,
    ]
}
fn authored() -> PolyMesh {
    let mut m = cube();
    for (&id, f) in &mut m.faces {
        f.corner_uvs = f.vertices.iter().map(|v| uv(id, m.vertices[v])).collect();
        m.game_attributes.uv1.insert(
            id,
            f.vertices
                .iter()
                .map(|v| uv(id, m.vertices[v]).map(|x| x * 2.))
                .collect(),
        );
        m.game_attributes.colors.insert(
            id,
            f.vertices
                .iter()
                .map(|v| color(id, m.vertices[v]))
                .collect(),
        );
    }
    m
}
fn edge(m: &PolyMesh) -> EdgeId {
    *m.edges
        .iter()
        .find(|(_, e)| {
            e.vertices
                .iter()
                .all(|v| m.vertices[v][0] == -1. && m.vertices[v][1] == -1.)
        })
        .unwrap()
        .0
}
fn close<const N: usize>(a: [f32; N], b: [f32; N]) {
    for k in 0..N {
        assert!(
            (a[k] - b[k]).abs() <= 4. * f32::EPSILON * a[k].abs().max(b[k].abs()).max(1.),
            "{a:?} != {b:?}"
        );
    }
}
#[test]
fn generated_charts_preserve_varying_parent_charts_and_sample_one_explicit_color_ancestor() {
    for profile in [false, true] {
        for segments in [1, 4, 16] {
            let mut m = authored();
            let edge = edge(&m);
            let selected = m.edges[&edge].vertices;
            let sides = m
                .faces
                .iter()
                .filter(|(_, f)| selected.iter().all(|v| f.vertices.contains(v)))
                .map(|(&id, _)| id)
                .collect::<Vec<_>>();
            let color_parent = *sides.iter().min().unwrap();
            // Keep one remote seam and crease unchanged; allow authored seams
            // on the selected neighborhood under the explicit chart policy.
            let remote = *m
                .edges
                .iter()
                .find(|(_, e)| {
                    e.vertices
                        .iter()
                        .all(|v| m.vertices[v][0] == 1. && m.vertices[v][1] == 1.)
                })
                .unwrap()
                .0;
            m.edges.get_mut(&remote).unwrap().seam = true;
            m.edges.get_mut(&remote).unwrap().crease = 0.7;
            m.edges.get_mut(&edge).unwrap().seam = true;
            let side_seam = *m
                .edges
                .iter()
                .find(|(_, e)| e.vertices.contains(&selected[0]) && e.vertices != selected)
                .unwrap()
                .0;
            let far_seam_endpoint = *m.edges[&side_seam]
                .vertices
                .iter()
                .find(|v| !selected.contains(v))
                .unwrap();
            m.edges.get_mut(&side_seam).unwrap().seam = true;
            let before = m.clone();
            let op = if profile {
                Operation::BevelProfile {
                    edges: vec![edge],
                    width: 0.2,
                    segments,
                    attribute_policy: BevelAttributePolicy::GeneratedCharts,
                }
            } else {
                Operation::PrismaticBevel {
                    edges: vec![edge],
                    width: 0.2,
                    segments,
                    attribute_policy: BevelAttributePolicy::GeneratedCharts,
                }
            };
            let p = plan(&m, &op).unwrap();
            let out = evaluate_reference(&p).unwrap();
            assert_eq!(m, before);
            assert_eq!(out.edges[&remote], m.edges[&remote]);
            assert!(out.edges.values().any(|e| e.seam
                && e.vertices.contains(&far_seam_endpoint)
                && e.vertices.iter().any(|v| !m.vertices.contains_key(v))));
            for (&id, f) in &out.faces {
                if m.faces.contains_key(&id) {
                    for (i, v) in f.vertices.iter().enumerate() {
                        close(f.corner_uvs[i], uv(id, out.vertices[v]));
                        close(
                            out.game_attributes.uv1[&id][i],
                            uv(id, out.vertices[v]).map(|x| x * 2.),
                        );
                        close(
                            out.game_attributes.colors[&id][i],
                            color(id, out.vertices[v]),
                        );
                        if let Some(j) = m.faces[&id].vertices.iter().position(|x| x == v) {
                            assert_eq!(f.corner_uvs[i], m.faces[&id].corner_uvs[j]);
                            assert_eq!(
                                out.game_attributes.uv1[&id][i],
                                m.game_attributes.uv1[&id][j]
                            );
                            assert_eq!(
                                out.game_attributes.colors[&id][i],
                                m.game_attributes.colors[&id][j]
                            );
                        }
                    }
                } else {
                    assert_eq!(p.provenance[&id], sides);
                    assert_eq!(out.game_attributes.uv1[&id], f.corner_uvs);
                    for (i, v) in f.vertices.iter().enumerate() {
                        assert_eq!(
                            out.game_attributes.colors[&id][i],
                            color(color_parent, [-1., -1., out.vertices[v][2]])
                        );
                    }
                }
            }
            let strips = &p.output_roles["bevel_faces"];
            let boundary = out
                .edges
                .values()
                .filter(|e| {
                    let incident = out
                        .faces
                        .iter()
                        .filter(|(_, f)| e.vertices.iter().all(|v| f.vertices.contains(v)))
                        .map(|(id, _)| strips.contains(id))
                        .collect::<Vec<_>>();
                    incident.contains(&true) && incident.contains(&false)
                })
                .collect::<Vec<_>>();
            assert_eq!(boundary.len(), 2 + 2 * segments as usize);
            assert!(boundary.iter().all(|e| e.seam));
            validate(&out).unwrap();
        }
    }
}
#[test]
fn generated_policy_rejects_partial_side_channels_atomically_and_legacy_stays_opt_in() {
    let mut m = authored();
    let edge = edge(&m);
    let selected = m.edges[&edge].vertices;
    let side = *m
        .faces
        .iter()
        .find(|(_, f)| selected.iter().all(|v| f.vertices.contains(v)))
        .unwrap()
        .0;
    let legacy = Operation::PrismaticBevel {
        edges: vec![edge],
        width: 0.2,
        segments: 4,
        attribute_policy: BevelAttributePolicy::Legacy,
    };
    assert!(plan(&m, &legacy).is_err());
    assert!(
        !serde_json::to_string(&legacy)
            .unwrap()
            .contains("attribute_policy")
    );
    let op = Operation::PrismaticBevel {
        edges: vec![edge],
        width: 0.2,
        segments: 4,
        attribute_policy: BevelAttributePolicy::GeneratedCharts,
    };
    for colors in [false, true] {
        let mut partial = m.clone();
        if colors {
            partial.game_attributes.colors.remove(&side);
        } else {
            partial.game_attributes.uv1.remove(&side);
        }
        let before = partial.clone();
        assert!(
            plan(&partial, &op)
                .unwrap_err()
                .to_string()
                .contains("all-or-none")
        );
        assert_eq!(partial, before);
    }
    let mut protected = m.clone();
    protected.edges.get_mut(&edge).unwrap().crease = 0.5;
    let before = protected.clone();
    assert!(plan(&protected, &op).is_err());
    assert_eq!(protected, before);
    let other = *m.edges.keys().find(|&&id| id != edge).unwrap();
    let profile_network = Operation::BevelProfile {
        edges: vec![edge, other],
        width: 0.2,
        segments: 4,
        attribute_policy: BevelAttributePolicy::GeneratedCharts,
    };
    assert!(
        plan(&m, &profile_network)
            .unwrap_err()
            .to_string()
            .contains("exactly one")
    );
    m.game_attributes = game::Attributes::default();
    let out = evaluate_reference(&plan(&m, &op).unwrap()).unwrap();
    assert!(out.game_attributes.is_empty());
    let json = serde_json::to_value(&op).unwrap();
    let decoded: Operation = serde_json::from_value(json.clone()).unwrap();
    assert_eq!(serde_json::to_value(decoded).unwrap(), json);
}
