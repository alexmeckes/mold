use mesh_model::{
    perforated_region_extrude::{NamedHole, Params},
    *,
};
use std::collections::{BTreeMap, BTreeSet};
fn source() -> PolyMesh {
    serde_json::from_str(include_str!("fixtures/perforated-region-saddle.mesh.json")).unwrap()
}
fn selected(m: &PolyMesh) -> Vec<FaceId> {
    m.faces
        .iter()
        .filter_map(|(&id, f)| f.quad_diagonal.is_some().then_some(id))
        .collect()
}
fn pair(mut p: [VertexId; 2]) -> [VertexId; 2] {
    p.sort();
    p
}
fn hole(m: &PolyMesh) -> NamedHole {
    let cap = selected(m)
        .iter()
        .flat_map(|id| m.faces[id].vertices.iter().copied())
        .collect::<BTreeSet<_>>();
    NamedHole {
        name: "vent".into(),
        edges: m
            .edges
            .iter()
            .filter_map(|(&id, e)| {
                e.vertices
                    .iter()
                    .all(|v| {
                        let p = m.vertices[v];
                        cap.contains(v) && p[0].abs() == 1. && p[1].abs() == 1.
                    })
                    .then_some(id)
            })
            .collect(),
    }
}
fn params(rise: f32, segments: u32) -> Params {
    Params {
        direction: [0., 0., 1.],
        offset: [0., 0., rise],
        scale: [1., 1.],
        twist_degrees: 0.,
        segments,
        pivot: [0.; 3],
        tangent: [1., 0., 0.],
    }
}
fn op(m: &PolyMesh, p: Params) -> Operation {
    Operation::ExtrudePerforatedRegion {
        faces: selected(m),
        holes: vec![hole(m)],
        params: Box::new(p),
    }
}
fn volume(m: &PolyMesh) -> f64 {
    let t = triangulate(m).unwrap();
    t.mesh
        .triangles
        .iter()
        .map(|q| {
            let [a, b, c] = q.map(|i| t.mesh.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
fn check_fields(source: &PolyMesh, out: &PolyMesh, cap: &[FaceId]) {
    for (id, face) in &source.faces {
        let f = &out.faces[id];
        assert_eq!(
            serde_json::to_vec(&face.corner_uvs).unwrap(),
            serde_json::to_vec(&f.corner_uvs).unwrap()
        );
        assert_eq!(
            serde_json::to_vec(&source.game_attributes.uv1.get(id)).unwrap(),
            serde_json::to_vec(&out.game_attributes.uv1.get(id)).unwrap()
        );
        assert_eq!(
            serde_json::to_vec(&source.game_attributes.colors.get(id)).unwrap(),
            serde_json::to_vec(&out.game_attributes.colors.get(id)).unwrap()
        );
        assert_eq!(face.material, f.material);
        assert_eq!(face.shading, f.shading);
        if !cap.contains(id) {
            assert_eq!(
                serde_json::to_vec(face).unwrap(),
                serde_json::to_vec(f).unwrap()
            );
        } else {
            assert_eq!(face.quad_diagonal, f.quad_diagonal);
        }
    }
    for (id, p) in &source.vertices {
        if let Some(q) = out.vertices.get(id) {
            assert_eq!(p.map(f32::to_bits), q.map(f32::to_bits));
        }
    }
}
#[test]
fn warped_annular_cap_lifts_with_exact_physical_volume_bore_and_owner_fields() {
    let mut m = source();
    let cap = selected(&m);
    assert_eq!(cap.len(), 4);
    assert_eq!(
        (m.vertices.len(), m.edges.len(), m.faces.len()),
        (16, 32, 16)
    );
    assert!((volume(&m) - 24.).abs() < 1e-12);
    for (&id, f) in &mut m.faces {
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| {
                let p = m.vertices[v];
                [p[0] / 4. + 0.5, p[1] / 4. + 0.5]
            })
            .collect();
        m.game_attributes.uv1.insert(id, f.corner_uvs.clone());
        // Deliberate chart/color discontinuities across owners remain local.
        m.game_attributes.colors.insert(
            id,
            vec![[if cap.contains(&id) { 0.25 } else { 0.75 }, 0.5, 0.625, 1.]; f.vertices.len()],
        );
        if cap.contains(&id) {
            f.material = 10 + (id.0 % 4) as u32;
            f.shading = FaceShading::Smooth;
        }
        f.corner_uvs[0][0] = -0.;
        m.game_attributes.uv1.get_mut(&id).unwrap()[0][0] = -0.;
    }
    for edge in m.edges.values_mut() {
        edge.vertices.reverse();
        edge.crease = if edge.vertices[0].0 % 2 == 0 {
            -0.
        } else {
            0.375
        };
    }
    let frozen = serde_json::to_vec(&m).unwrap();
    let old_hit = spatial::SpatialIndex::new(&m)
        .unwrap()
        .ray_cast([1.5, 0., 5.], [0., 0., -1.])
        .unwrap()
        .unwrap();
    for (rise, segments) in [(0.5, 1), (0.75, 1), (0.5, 4)] {
        let p = plan(&m, &op(&m, params(rise, segments))).unwrap();
        let out = evaluate_reference(&p).unwrap();
        validate(&out).unwrap();
        let walls = 8 * segments as usize;
        assert_eq!(
            (out.vertices.len(), out.edges.len(), out.faces.len()),
            (16 + walls, 32 + 2 * walls, 16 + walls)
        );
        assert_eq!(
            triangulate(&out).unwrap().mesh.triangles.len(),
            32 + 2 * walls
        );
        assert!((volume(&out) - (24. + 12. * f64::from(rise))).abs() < 1e-12);
        assert_eq!(p.output_roles["cap"], cap);
        assert_eq!(p.output_roles["cap"], p.output_roles["top"]);
        assert_eq!(p.output_roles["outer_walls"].len(), 4 * segments as usize);
        assert_eq!(
            p.output_roles["hole_walls.vent"].len(),
            4 * segments as usize
        );
        assert_eq!(p.output_roles["sides"].len(), walls);
        assert_eq!(p.output_roles["side_faces"], p.output_roles["sides"]);
        assert_eq!(p.output_roles["faces"].len(), 4 + walls);
        assert_eq!(p.output_roles["untouched"].len(), 12);
        assert_eq!(p.edge_roles["root"].len(), 8);
        assert_eq!(p.edge_roles["top"].len(), 8);
        assert_eq!(p.edge_roles["root.vent"], hole(&m).edges);
        assert_eq!(p.edge_roles["top.vent"].len(), 4);
        assert!(p.literal_positions);
        check_fields(&m, &out, &cap);
        let original = cap
            .iter()
            .flat_map(|id| m.faces[id].vertices.iter().copied())
            .collect::<BTreeSet<_>>();
        let mapping = original
            .iter()
            .copied()
            .zip(p.vertex_roles["top"].iter().copied())
            .collect::<BTreeMap<_, _>>();
        for (old, new) in &mapping {
            let a = m.vertices[old];
            let b = out.vertices[new];
            assert_eq!(a[0].to_bits(), b[0].to_bits());
            assert_eq!(a[1].to_bits(), b[1].to_bits());
            assert_eq!(f64::from(b[2]) - f64::from(a[2]), f64::from(rise));
        }
        let output_edges = out
            .edges
            .iter()
            .map(|(&id, e)| (pair(e.vertices), (id, e)))
            .collect::<BTreeMap<_, _>>();
        for (&id, e) in &m.edges {
            if let Some(f) = out.edges.get(&id) {
                assert_eq!(e.vertices, f.vertices);
                assert_eq!(e.crease.to_bits(), f.crease.to_bits());
            }
            if let [Some(a), Some(b)] = e.vertices.map(|v| mapping.get(&v).copied()) {
                assert_eq!(
                    e.crease.to_bits(),
                    output_edges[&pair([a, b])].1.crease.to_bits()
                );
            }
        }
        for id in &p.output_roles["sides"] {
            let parent = p.provenance[id].as_slice();
            assert_eq!(parent.len(), 1);
            assert!(cap.contains(&parent[0]));
            let owner = &m.faces[&parent[0]];
            let face = &out.faces[id];
            assert_eq!(face.material, owner.material);
            assert_eq!(face.shading, owner.shading);
            assert_eq!(out.game_attributes.uv1[id], face.corner_uvs);
            assert!(
                out.game_attributes.colors[id]
                    .iter()
                    .all(|c| *c == m.game_attributes.colors[&parent[0]][0])
            );
            for i in 0..4 {
                assert!(
                    output_edges[&pair([face.vertices[i], face.vertices[(i + 1) % 4]])]
                        .1
                        .seam
                );
            }
        }
        let index = spatial::SpatialIndex::new(&out).unwrap();
        assert!(
            index
                .ray_cast([0., 0., 5.], [0., 0., -1.])
                .unwrap()
                .is_none()
        );
        let top = index
            .ray_cast([1.5, 0., 5.], [0., 0., -1.])
            .unwrap()
            .unwrap();
        assert_eq!(top.point[2] - old_hit.point[2], f64::from(rise));
        assert!(cap.contains(&top.face));
        let inner = index
            .ray_cast([0., 0., 0.125], [1., 0., 0.])
            .unwrap()
            .unwrap();
        assert!(p.output_roles["hole_walls.vent"].contains(&inner.face));
        let outer = index
            .ray_cast([3., 0., 0.125], [-1., 0., 0.])
            .unwrap()
            .unwrap();
        assert!(p.output_roles["outer_walls"].contains(&outer.face));
        assert_eq!(frozen, serde_json::to_vec(&m).unwrap());
    }
}
#[test]
fn two_independently_named_ports_remain_open_and_cannot_alias_targets() {
    let params = serde_json::from_str(include_str!(
        "fixtures/perforated-region-two-ports.params.json"
    ))
    .unwrap();
    let source = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::IndexedSurface {
                params: Box::new(params),
            },
        )
        .unwrap(),
    )
    .unwrap();
    let top = source
        .faces
        .iter()
        .filter_map(|(&id, f)| (f.vertices.len() == 3).then_some(id))
        .collect::<Vec<_>>();
    assert_eq!(top.len(), 26);
    let mut incidence = BTreeMap::<[VertexId; 2], usize>::new();
    for id in &top {
        let f = &source.faces[id];
        for (i, j) in f.boundary_corner_pairs().unwrap() {
            *incidence
                .entry(pair([f.vertices[i], f.vertices[j]]))
                .or_default() += 1;
        }
    }
    let holes = [("sensor", -1.), ("coolant", 1.)].map(|(name, x)| NamedHole {
        name: name.into(),
        edges: source
            .edges
            .iter()
            .filter_map(|(&id, e)| {
                (incidence.get(&pair(e.vertices)) == Some(&1)
                    && e.vertices.iter().all(|v| {
                        let p = source.vertices[v];
                        (p[0] - x).abs() <= 0.5 && p[1].abs() <= 0.5
                    }))
                .then_some(id)
            })
            .collect(),
    });
    assert!(holes.iter().all(|h| h.edges.len() == 4));
    let frozen = serde_json::to_vec(&source).unwrap();
    let op = |holes: Vec<NamedHole>| Operation::ExtrudePerforatedRegion {
        faces: top.clone(),
        holes,
        params: Box::new(params_for_two()),
    };
    assert!(plan(&source, &op(vec![holes[0].clone()])).is_err());
    let mut duplicate = holes.to_vec();
    duplicate[1].edges = duplicate[0].edges.clone();
    assert!(plan(&source, &op(duplicate)).is_err());
    let p = plan(&source, &op(holes.to_vec())).unwrap();
    let out = evaluate_reference(&p).unwrap();
    validate(&out).unwrap();
    assert!((volume(&source) - 2509. / 96.).abs() < 1e-12);
    assert!((volume(&out) - 3133. / 96.).abs() < 1e-12);
    assert_eq!(
        (out.vertices.len(), out.edges.len(), out.faces.len()),
        (72, 161, 87)
    );
    assert_eq!(triangulate(&out).unwrap().mesh.triangles.len(), 148);
    let index = spatial::SpatialIndex::new(&out).unwrap();
    for (name, x) in [("sensor", -1.), ("coolant", 1.)] {
        assert!(
            index
                .ray_cast([x, 0., 3.], [0., 0., -1.])
                .unwrap()
                .is_none()
        );
        let hit = index
            .ray_cast([x, 0., 0.25], [if x < 0. { 1. } else { -1. }, 0., 0.])
            .unwrap()
            .unwrap();
        assert!(p.output_roles[&format!("hole_walls.{name}")].contains(&hit.face));
        assert_eq!(p.edge_roles[&format!("root.{name}")].len(), 4);
    }
    assert_eq!(frozen, serde_json::to_vec(&source).unwrap());
}
fn params_for_two() -> Params {
    params(0.5, 1)
}
fn add_sheet(source: &PolyMesh, positions: Vec<[f64; 3]>) -> PolyMesh {
    evaluate_reference(
        &plan(
            source,
            &Operation::IndexedSurface {
                params: Box::new(indexed_surface::Params {
                    positions,
                    faces: vec![vec![0, 1, 2]],
                    face_groups: BTreeMap::new(),
                    vertex_groups: BTreeMap::new(),
                    coordinate_bound: 8.,
                    max_rounding_error: 0.,
                    material: 99,
                }),
            },
        )
        .unwrap(),
    )
    .unwrap()
}
#[test]
fn protected_contact_rejects_while_real_clearance_and_bore_survive() {
    let source = source();
    let cap = selected(&source);
    let holes = vec![hole(&source)];
    for z in [0.5, 0.75] {
        // These points lie on physical triangle [0,2,3] of the frozen east
        // cap quad: z=x/4+y/2-1/2. The bilinear saddle is NOT the oracle.
        let sheet = |gap: f64| {
            [[1.375, -0.125], [1.625, -0.125], [1.5, 0.125]]
                .map(|[x, y]| [x, y, 0.25 * x + 0.5 * y - 0.5 + z + gap])
                .to_vec()
        };
        let m = add_sheet(&source, sheet(0.));
        let before = serde_json::to_vec(&m).unwrap();
        assert!(
            plan(
                &m,
                &Operation::ExtrudePerforatedRegion {
                    faces: cap.clone(),
                    holes: holes.clone(),
                    params: Box::new(params(z as f32, 1))
                }
            )
            .is_err()
        );
        assert_eq!(before, serde_json::to_vec(&m).unwrap());
        for gap in [-1. / 1048576., 1. / 1048576.] {
            let separate = add_sheet(&source, sheet(gap));
            let p = plan(
                &separate,
                &Operation::ExtrudePerforatedRegion {
                    faces: cap.clone(),
                    holes: holes.clone(),
                    params: Box::new(params(z as f32, 1)),
                },
            )
            .unwrap();
            assert_eq!(p.output_roles["untouched"].len(), 13);
        }
    }
    let bore = add_sheet(
        &source,
        vec![
            [-0.125, -0.125, 0.5],
            [0.125, -0.125, 0.5],
            [0., 0.125, 0.5],
        ],
    );
    let p = plan(
        &bore,
        &Operation::ExtrudePerforatedRegion {
            faces: cap.clone(),
            holes: holes.clone(),
            params: Box::new(params(0.5, 1)),
        },
    )
    .unwrap();
    assert_eq!(p.output_roles["untouched"].len(), 13);
    // A fixed remote chart, used vertices and reversed stored endpoints survive.
    let mut separate = add_sheet(
        &source,
        vec![[4., 0., -1.], [4.25, 0., -1.], [4., 0.25, -1.]],
    );
    for p in separate.vertices.values_mut().filter(|p| p[0] >= 4.) {
        if p[1] == 0. {
            p[1] = -0.;
        }
    }
    for e in separate
        .edges
        .values_mut()
        .filter(|e| e.vertices.iter().all(|v| separate.vertices[v][0] >= 4.))
    {
        e.vertices.reverse();
        e.crease = -0.;
        e.seam = true;
    }
    let p = plan(
        &separate,
        &Operation::ExtrudePerforatedRegion {
            faces: cap,
            holes,
            params: Box::new(params(0.5, 1)),
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    check_fields(&separate, &out, &p.output_roles["cap"]);
    for (id, e) in &separate.edges {
        if e.vertices.iter().all(|v| separate.vertices[v][0] >= 4.) {
            assert_eq!(
                serde_json::to_vec(e).unwrap(),
                serde_json::to_vec(&out.edges[id]).unwrap()
            );
        }
    }
}
#[test]
fn malformed_rims_partial_patches_folded_projection_and_legacy_routes_reject_atomically() {
    let m = source();
    let cap = selected(&m);
    let vent = hole(&m);
    let before = serde_json::to_vec(&m).unwrap();
    for named in [
        vec![],
        vec![NamedHole {
            name: "bad space".into(),
            edges: vent.edges.clone(),
        }],
        vec![NamedHole {
            name: "vent".into(),
            edges: vent.edges[..3].to_vec(),
        }],
        vec![NamedHole {
            name: "vent".into(),
            edges: vec![EdgeId(u64::MAX); 4],
        }],
        vec![vent.clone(); 17],
    ] {
        assert!(
            plan(
                &m,
                &Operation::ExtrudePerforatedRegion {
                    faces: cap.clone(),
                    holes: named,
                    params: Box::new(params(0.5, 1))
                }
            )
            .is_err()
        );
    }
    let mut extra = vent.clone();
    extra
        .edges
        .push(*m.edges.keys().find(|id| !vent.edges.contains(id)).unwrap());
    assert!(
        plan(
            &m,
            &Operation::ExtrudePerforatedRegion {
                faces: cap.clone(),
                holes: vec![extra],
                params: Box::new(params(0.5, 1))
            }
        )
        .is_err()
    );
    let vertices = cap
        .iter()
        .flat_map(|id| m.faces[id].vertices.iter().copied())
        .collect::<BTreeSet<_>>();
    let outer = NamedHole {
        name: "not_inner".into(),
        edges: m
            .edges
            .iter()
            .filter_map(|(&id, e)| {
                e.vertices
                    .iter()
                    .all(|v| {
                        vertices.contains(v)
                            && m.vertices[v][0].abs() == 2.
                            && m.vertices[v][1].abs() == 2.
                    })
                    .then_some(id)
            })
            .collect(),
    };
    assert_eq!(outer.edges.len(), 4);
    assert!(
        plan(
            &m,
            &Operation::ExtrudePerforatedRegion {
                faces: cap.clone(),
                holes: vec![outer],
                params: Box::new(params(0.5, 1))
            }
        )
        .is_err()
    );
    for faces in [vec![], cap[..3].to_vec(), vec![cap[0], cap[0]]] {
        assert!(
            plan(
                &m,
                &Operation::ExtrudePerforatedRegion {
                    faces,
                    holes: vec![vent.clone()],
                    params: Box::new(params(0.5, 1))
                }
            )
            .is_err()
        );
    }
    for mut p in [
        params(0., 1),
        params(0.5, 0),
        params(0.5, 65),
        params(-4., 1),
        params(f32::from_bits(1), 1),
    ] {
        assert!(plan(&m, &op(&m, p.clone())).is_err());
        p.scale = [0., 1.];
        assert!(plan(&m, &op(&m, p)).is_err());
    }
    assert!(
        plan(
            &m,
            &Operation::ExtrudeCurvedRegion {
                faces: cap.clone(),
                params: params(0.5, 1)
            }
        )
        .unwrap_err()
        .to_string()
        .contains("disk")
    );
    assert!(
        plan(
            &m,
            &Operation::ExtrudeNormalRegion {
                faces: cap.clone(),
                params: extrude_normal_region::Params {
                    distance: 0.5,
                    taper: 1.,
                    segments: 1
                }
            }
        )
        .is_err()
    );
    // A proper rigid turn preserves the valid physical surface while making it
    // overhang the chosen dominant world projection. The authored hemisphere
    // still faces the tilted direction; the exact graph guard must reject it.
    let mut folded = m.clone();
    let vertices = cap
        .iter()
        .flat_map(|id| m.faces[id].vertices.iter().copied())
        .collect::<BTreeSet<_>>();
    for (&id, p) in &mut folded.vertices {
        if vertices.contains(&id) {
            p[2] *= 0.5;
        }
        let [x, y, z] = *p;
        *p = [z, y, -x];
    }
    validate(&folded).unwrap();
    let mut p = params(0.5, 1);
    p.direction = [0.75, 0., 1.];
    p.tangent = [0., 1., 0.];
    let error = plan(
        &folded,
        &Operation::ExtrudePerforatedRegion {
            faces: cap,
            holes: vec![vent],
            params: Box::new(p),
        },
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("dominant-axis projection"), "{error}");
    assert_eq!(before, serde_json::to_vec(&m).unwrap());
}

#[test]
fn raw_target_and_existing_source_budgets_are_checked_without_partial_edits() {
    let m = source();
    let mut holes = vec![hole(&m)];
    let edge = holes[0].edges[0];
    holes[0].edges.resize(65, edge);
    assert!(
        plan(
            &m,
            &Operation::ExtrudePerforatedRegion {
                faces: selected(&m),
                holes,
                params: Box::new(params(0.5, 1))
            }
        )
        .unwrap_err()
        .to_string()
        .contains("edge IDs")
    );
    let id = selected(&m)[0];
    assert!(
        plan(
            &m,
            &Operation::ExtrudePerforatedRegion {
                faces: vec![id; 1025],
                holes: vec![hole(&m)],
                params: Box::new(params(0.5, 1))
            }
        )
        .unwrap_err()
        .to_string()
        .contains("face IDs")
    );
    let mut huge = m.clone();
    while huge.faces.len() <= 4096 {
        let id = FaceId(huge.next_id);
        huge.next_id += 1;
        huge.faces.insert(id, m.faces[&selected(&m)[0]].clone());
    }
    assert!(
        plan(
            &huge,
            &Operation::ExtrudePerforatedRegion {
                faces: selected(&m),
                holes: vec![hole(&m)],
                params: Box::new(params(0.5, 1))
            }
        )
        .unwrap_err()
        .to_string()
        .contains("source exceeds")
    );
}
