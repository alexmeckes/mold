use mesh_model::{
    parting_cut::{self, Params},
    plane_trim::{KeepSide, Plane},
    *,
};
use std::collections::{BTreeMap, BTreeSet};

fn source() -> PolyMesh {
    let params =
        serde_json::from_str(include_str!("fixtures/section-mating-source.params.json")).unwrap();
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::IndexedSurface {
                params: Box::new(params),
            },
        )
        .unwrap(),
    )
    .unwrap()
}
fn params(center: f64, width: f64) -> Params {
    Params {
        plane: Plane {
            origin: [0., 0., center],
            normal: [-0.75, 0., 1.],
        },
        kerf_width: width,
        negative_material: 81,
        positive_material: 82,
        max_rounding_error: 0.,
    }
}
fn operation(m: &PolyMesh, p: Params) -> Operation {
    Operation::PartingCut {
        faces: m.faces.keys().copied().collect(),
        params: Box::new(p),
    }
}
fn publish(m: &PolyMesh, p: Params) -> (OperationPlan, PolyMesh) {
    let frozen = serde_json::to_vec(m).unwrap();
    let p = plan(m, &operation(m, p)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(frozen, serde_json::to_vec(m).unwrap());
    validate(&out).unwrap();
    (p, out)
}
fn volume(m: &PolyMesh, ids: &[FaceId]) -> f64 {
    let t = triangulate(m).unwrap();
    let ids = ids.iter().copied().collect::<BTreeSet<_>>();
    t.mesh
        .triangles
        .iter()
        .zip(&t.triangle_faces)
        .filter(|(_, f)| ids.contains(*f))
        .map(|(q, _)| {
            let [a, b, c] = q.map(|i| t.mesh.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
fn signature(m: &PolyMesh, ids: &[FaceId], fields: bool) -> Vec<Vec<u32>> {
    let mut result = vec![];
    for id in ids {
        let f = &m.faces[id];
        for t in face_triangles(m, f).unwrap() {
            let corners = t.map(|i| {
                let mut values = m.vertices[&f.vertices[i]].map(f32::to_bits).to_vec();
                if fields {
                    values.extend(f.corner_uvs[i].map(f32::to_bits));
                    for v in [
                        m.game_attributes.uv1.get(id).map(|v| v[i].to_vec()),
                        m.game_attributes.colors.get(id).map(|v| v[i].to_vec()),
                    ] {
                        values.push(u32::from(v.is_some()));
                        if let Some(v) = v {
                            values.extend(v.iter().map(|x| x.to_bits()));
                        }
                    }
                }
                values
            });
            let start = (0..3).min_by_key(|&i| &corners[i]).unwrap();
            let mut row = vec![f.material];
            for i in 0..3 {
                row.extend(&corners[(start + i) % 3]);
            }
            result.push(row);
        }
    }
    result.sort();
    result
}
fn manual(m: &PolyMesh, height: f64, keep: KeepSide, material: u32) -> PolyMesh {
    evaluate_reference(
        &plan(
            m,
            &Operation::PlaneTrim {
                faces: m.faces.keys().copied().collect(),
                params: Box::new(plane_trim::Params {
                    plane: Plane {
                        origin: [0., 0., height],
                        normal: [-0.75, 0., 1.],
                    },
                    keep,
                    cap: true,
                    material,
                    max_rounding_error: 0.,
                }),
            },
        )
        .unwrap(),
    )
    .unwrap()
}
fn retained(source: &PolyMesh, out: &PolyMesh) {
    for (id, p) in &source.vertices {
        if let Some(q) = out.vertices.get(id) {
            assert_eq!(p.map(f32::to_bits), q.map(f32::to_bits));
        }
    }
    for (id, f) in &source.faces {
        if let Some(g) = out.faces.get(id) {
            assert_eq!(
                serde_json::to_vec(f).unwrap(),
                serde_json::to_vec(g).unwrap()
            );
            assert_eq!(
                serde_json::to_vec(&source.game_attributes.uv1.get(id)).unwrap(),
                serde_json::to_vec(&out.game_attributes.uv1.get(id)).unwrap()
            );
            assert_eq!(
                serde_json::to_vec(&source.game_attributes.colors.get(id)).unwrap(),
                serde_json::to_vec(&out.game_attributes.colors.get(id)).unwrap()
            );
        }
    }
    for (id, e) in &source.edges {
        if let Some(g) = out.edges.get(id) {
            assert_eq!(
                serde_json::to_vec(e).unwrap(),
                serde_json::to_vec(g).unwrap()
            );
        }
    }
}
#[test]
fn physical_kerf_matches_both_independent_manual_halves_and_exact_volumes() {
    let mut m = source();
    // Varying per-corner fields, a signed zero and reversed edge storage must
    // survive the same physical triangle interpolation as the frozen controls.
    for (&id, f) in &m.faces {
        m.game_attributes.uv1.insert(
            id,
            f.vertices
                .iter()
                .map(|v| {
                    let p = m.vertices[v];
                    [p[0] * 0.125 + 0.5, p[2] * 0.125 + 0.5]
                })
                .collect(),
        );
        m.game_attributes.colors.insert(
            id,
            f.vertices
                .iter()
                .map(|v| {
                    let p = m.vertices[v];
                    [
                        p[0] * 0.125 + 0.5,
                        p[1] * 0.25 + 0.5,
                        p[2] * 0.125 + 0.5,
                        0.875,
                    ]
                })
                .collect(),
        );
    }
    m.game_attributes.uv1.values_mut().next().unwrap()[0][0] = -0.;
    for edge in m.edges.values_mut().step_by(2) {
        edge.vertices.reverse();
        edge.seam = true;
        edge.crease = -0.;
    }
    for (center, width, low, high, neg_vol, pos_vol) in [
        (
            1.,
            0.625,
            39. / 64.,
            89. / 64.,
            32103435. / 8388608.,
            16331211. / 8388608.,
        ),
        (
            1.25,
            0.3125,
            135. / 128.,
            185. / 128.,
            406472715. / 67108864.,
            350816609. / 201326592.,
        ),
    ] {
        let (p, out) = publish(&m, params(center, width));
        assert_eq!(
            (out.vertices.len(), out.edges.len(), out.faces.len()),
            (48, 136, 88)
        );
        assert_eq!(triangulate(&out).unwrap().mesh.triangles.len(), 96);
        assert_eq!(p.output_roles["negative"].len(), 44);
        assert_eq!(p.output_roles["positive"].len(), 44);
        assert_eq!(p.output_roles["negative_caps"].len(), 16);
        assert_eq!(p.output_roles["positive_caps"].len(), 16);
        assert!(p.output_roles["untouched"].is_empty());
        assert!((volume(&out, &p.output_roles["negative"]) - neg_vol).abs() < 1e-12);
        assert!((volume(&out, &p.output_roles["positive"]) - pos_vol).abs() < 1e-12);
        for (role, h, keep, material) in [
            ("negative", low, KeepSide::Negative, 81),
            ("positive", high, KeepSide::Positive, 82),
        ] {
            let other = manual(&m, h, keep, material);
            assert_eq!(
                signature(&out, &p.output_roles[role], true),
                signature(
                    &other,
                    &other.faces.keys().copied().collect::<Vec<_>>(),
                    true
                )
            );
            let caps = &p.output_roles[&format!("{role}_caps")];
            for id in caps {
                for v in &out.faces[id].vertices {
                    let a = out.vertices[v].map(f64::from);
                    assert_eq!(a[2] - 0.75 * a[0], h);
                }
            }
        }
        let max_negative = p.output_roles["negative"]
            .iter()
            .flat_map(|f| out.faces[f].vertices.iter())
            .map(|v| {
                let q = out.vertices[v].map(f64::from);
                -0.6 * q[0] + 0.8 * q[2]
            })
            .fold(f64::NEG_INFINITY, f64::max);
        let min_positive = p.output_roles["positive"]
            .iter()
            .flat_map(|f| out.faces[f].vertices.iter())
            .map(|v| {
                let q = out.vertices[v].map(f64::from);
                -0.6 * q[0] + 0.8 * q[2]
            })
            .fold(f64::INFINITY, f64::min);
        assert!((min_positive - max_negative - width).abs() < 1e-14);
        retained(&m, &out);
    }
}
#[test]
fn reversed_rescaled_and_translated_authored_planes_keep_physical_halves() {
    let m = source();
    let (p, out) = publish(&m, params(1., 0.625));
    let original = signature(&out, &p.output_roles["faces"], false);
    let mut reverse = params(1., 0.625);
    reverse.plane.normal = [0.75, 0., -1.];
    reverse.negative_material = 82;
    reverse.positive_material = 81;
    let (q, other) = publish(&m, reverse);
    assert_eq!(original, signature(&other, &q.output_roles["faces"], false));
    assert_eq!(
        signature(&out, &p.output_roles["negative"], false),
        signature(&other, &q.output_roles["positive"], false)
    );
    for scale in [0.125, 8.] {
        let mut params = params(1., 0.625);
        params.plane.normal = params.plane.normal.map(|x| x * scale);
        let (q, other) = publish(&m, params);
        assert_eq!(original, signature(&other, &q.output_roles["faces"], false));
    }
    let mut shifted = m.clone();
    for p in shifted.vertices.values_mut() {
        for k in 0..3 {
            p[k] += [8., -4., 16.][k];
        }
    }
    let mut params = params(1., 0.625);
    params.plane.origin = [8., -4., 17.];
    let (q, mut other) = publish(&shifted, params);
    for p in other.vertices.values_mut() {
        for k in 0..3 {
            p[k] -= [8., -4., 16.][k];
        }
    }
    assert_eq!(original, signature(&other, &q.output_roles["faces"], false));
}
#[test]
fn crossing_side_faces_and_edges_have_two_on_source_descendants() {
    let m = source();
    let (p, out) = publish(&m, params(1., 0.625));
    let requested = m.edges.keys().copied().collect::<BTreeSet<_>>();
    let map = parting_cut::edge_descendants(
        &p,
        &out,
        &m.faces.keys().copied().collect::<Vec<_>>(),
        &params(1., 0.625),
        &requested,
    )
    .unwrap();
    let caps = p.output_roles["caps"]
        .iter()
        .copied()
        .collect::<BTreeSet<_>>();
    let mut both = 0;
    for (id, edge) in &m.edges {
        let h = edge.vertices.map(|v| {
            let p = m.vertices[&v].map(f64::from);
            p[2] - 0.75 * p[0]
        });
        if h[0].min(h[1]) < 39. / 64. && h[0].max(h[1]) > 89. / 64. {
            both += 1;
            assert_eq!(map[id].len(), 2);
            for child in &map[id] {
                let e = &out.edges[child];
                assert!(e.vertices.iter().any(|v| edge.vertices.contains(v)));
                assert!(e.vertices.iter().any(|v| v.0 >= m.next_id));
                for (&f, face) in &out.faces {
                    if face
                        .vertices
                        .iter()
                        .filter(|v| e.vertices.contains(v))
                        .count()
                        == 2
                    {
                        assert!(!caps.contains(&f));
                        assert_eq!(p.provenance[&f].len(), 1);
                    }
                }
            }
        } else {
            assert_eq!(map[id], vec![*id]);
        }
    }
    assert_eq!(both, 8);
    let clipped = m
        .faces
        .keys()
        .filter(|f| !out.faces.contains_key(f))
        .copied()
        .collect::<Vec<_>>();
    assert_eq!(clipped.len(), 8);
    for old in clipped {
        for role in ["negative", "positive"] {
            assert!(
                p.output_roles[role]
                    .iter()
                    .any(|f| !caps.contains(f) && p.provenance[f] == vec![old])
            );
        }
    }
    let mut malformed = p.clone();
    let edge = *requested.first().unwrap();
    let vertex = malformed.source.edges[&edge].vertices[0];
    malformed.source.vertices.remove(&vertex);
    assert!(
        parting_cut::edge_descendants(
            &malformed,
            &out,
            &m.faces.keys().copied().collect::<Vec<_>>(),
            &params(1., 0.625),
            &BTreeSet::from([edge])
        )
        .is_err()
    );
}
#[test]
fn individually_accepted_halves_fail_the_joint_feature_bound_atomically() {
    let m = source();
    let low = 1. + 5. / 268435456.;
    let high = 2. - 1. / 4096.;
    for (h, keep) in [(low, KeepSide::Negative), (high, KeepSide::Positive)] {
        let mut p = plane_trim::Params {
            plane: Plane {
                origin: [0., 0., h],
                normal: [-0.75, 0., 1.],
            },
            keep,
            cap: true,
            material: 81,
            max_rounding_error: 1e-5,
        };
        p.material = if keep == KeepSide::Negative { 81 } else { 82 };
        assert!(
            plan(
                &m,
                &Operation::PlaneTrim {
                    faces: m.faces.keys().copied().collect(),
                    params: Box::new(p)
                }
            )
            .is_ok()
        );
    }
    let mut p = params((low + high) / 2., (high - low) * 0.8);
    p.max_rounding_error = 1e-5;
    let before = serde_json::to_vec(&m).unwrap();
    let error = plan(&m, &operation(&m, p)).unwrap_err().to_string();
    assert!(error.contains("joint source/result/kerf"), "{error}");
    assert_eq!(before, serde_json::to_vec(&m).unwrap());
}
#[test]
fn protected_holed_components_are_copied_once_with_original_records() {
    let mut m: PolyMesh = serde_json::from_str(include_str!(
        "fixtures/plane-trim-mixed-components.mesh.json"
    ))
    .unwrap();
    let selected = m
        .faces
        .iter()
        .filter_map(|(&f, p)| (p.material == 5).then_some(f))
        .collect::<Vec<_>>();
    let protected = m
        .faces
        .keys()
        .filter(|f| !selected.contains(f))
        .copied()
        .collect::<BTreeSet<_>>();
    let vertices = protected
        .iter()
        .flat_map(|f| m.faces[f].vertices.iter().copied())
        .collect::<BTreeSet<_>>();
    for (&id, f) in &m.faces {
        if protected.contains(&id) {
            m.game_attributes
                .uv1
                .insert(id, vec![[-0., 0.75]; f.vertices.len()]);
            m.game_attributes
                .colors
                .insert(id, vec![[0.25, 0.5, 0.75, 1.]; f.vertices.len()]);
        }
    }
    for e in m
        .edges
        .values_mut()
        .filter(|e| e.vertices.iter().all(|v| vertices.contains(v)))
    {
        e.vertices.reverse();
        e.seam = true;
        e.crease = -0.;
    }
    // The stock is 2.5 units high. A cut at height 0.75 traverses
    // its triangle diagonals at 3/10, which exceeds zero rounding error.
    let mut inexact = params(1., 0.5);
    inexact.plane.normal = [0., 0., 1.];
    let rejection = plan(
        &m,
        &Operation::PartingCut {
            faces: selected.clone(),
            params: Box::new(inexact),
        },
    )
    .unwrap_err();
    assert!(rejection.to_string().contains("binary32 conversion"));

    // The quarter and three-quarter stations have exact dyadic targets.
    let mut p = params(1.25, 1.25);
    p.plane.normal = [0., 0., 1.];
    let plan = plan(
        &m,
        &Operation::PartingCut {
            faces: selected,
            params: Box::new(p.clone()),
        },
    )
    .unwrap();
    let out = evaluate_reference(&plan).unwrap();
    retained(&m, &out);
    assert_eq!(
        plan.output_roles["untouched"]
            .iter()
            .copied()
            .collect::<BTreeSet<_>>(),
        protected
    );
    for id in &protected {
        assert_eq!(
            serde_json::to_vec(&m.faces[id]).unwrap(),
            serde_json::to_vec(&out.faces[id]).unwrap()
        );
    }
    for id in &vertices {
        assert_eq!(
            m.vertices[id].map(f32::to_bits),
            out.vertices[id].map(f32::to_bits)
        );
    }
    assert_eq!(
        out.faces
            .values()
            .filter(|f| !f.hole_starts.is_empty())
            .count(),
        2
    );
    let protected_edges = m
        .edges
        .iter()
        .filter(|(_, e)| e.vertices.iter().all(|v| vertices.contains(v)))
        .map(|(&id, _)| id)
        .collect();
    let descendants = parting_cut::edge_descendants(
        &plan,
        &out,
        &plan
            .source
            .faces
            .keys()
            .filter(|id| !protected.contains(*id))
            .copied()
            .collect::<Vec<_>>(),
        &p,
        &protected_edges,
    )
    .unwrap();
    for (id, children) in descendants {
        assert_eq!(children, vec![id]);
    }
}
#[test]
fn malformed_overbudget_unresolved_and_one_failed_half_leave_source_unchanged() {
    let m = source();
    let frozen = serde_json::to_vec(&m).unwrap();
    for width in [0., -1., f64::NAN, f64::INFINITY, f64::from_bits(1), 8.] {
        assert!(plan(&m, &operation(&m, params(1., width))).is_err());
        assert_eq!(frozen, serde_json::to_vec(&m).unwrap());
    }
    for (normal, origin) in [
        ([0.; 3], [0., 0., 1.]),
        ([f64::INFINITY, 0., 1.], [0., 0., 1.]),
        ([-0.75, 0., 1.], [0., 0., f64::MAX]),
    ] {
        let mut p = params(1., 0.625);
        p.plane.normal = normal;
        p.plane.origin = origin;
        assert!(plan(&m, &operation(&m, p)).is_err());
    }
    let mut p = params(1., 0.625);
    p.max_rounding_error = -1.;
    assert!(plan(&m, &operation(&m, p)).is_err());
    let id = *m.faces.keys().next().unwrap();
    for faces in [vec![], vec![id], vec![id, id], vec![FaceId(u64::MAX)]] {
        assert!(
            plan(
                &m,
                &Operation::PartingCut {
                    faces,
                    params: Box::new(params(1., 0.625))
                }
            )
            .is_err()
        );
    }
    // Negative half at h=1 is valid, positive plane at h=2 touches source vertices.
    manual(&m, 1., KeepSide::Negative, 81);
    assert!(plan(&m, &operation(&m, params(1.5, 0.8))).is_err());
    let mut huge = m.clone();
    let f = huge.faces[&id].clone();
    while huge.faces.len() <= 4096 {
        let id = FaceId(huge.next_id);
        huge.next_id += 1;
        huge.faces.insert(id, f.clone());
    }
    assert!(
        plan(
            &huge,
            &Operation::PartingCut {
                faces: vec![id],
                params: Box::new(params(1., 0.625))
            }
        )
        .unwrap_err()
        .to_string()
        .contains("source exceeds")
    );
    let mut exhausted = m.clone();
    exhausted.next_id = u64::MAX;
    assert!(plan(&exhausted, &operation(&exhausted, params(1., 0.625))).is_err());
    assert_eq!(frozen, serde_json::to_vec(&m).unwrap());
}

fn with_sheet(m: &PolyMesh, height: f64, gap: f64, bore: bool) -> PolyMesh {
    let x = if bore { 0. } else { 0.875 };
    let positions = [
        [x - 0.03125, -0.03125],
        [x + 0.03125, -0.03125],
        [x, 0.03125],
    ]
    .map(|[x, y]| [x, y, height + 0.75 * x + gap])
    .to_vec();
    evaluate_reference(
        &plan(
            m,
            &Operation::IndexedSurface {
                params: Box::new(indexed_surface::Params {
                    positions,
                    faces: vec![vec![0, 1, 2]],
                    face_groups: BTreeMap::new(),
                    vertex_groups: BTreeMap::new(),
                    coordinate_bound: 32.,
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
fn either_cap_rejects_protected_contact_but_keeps_real_gaps_and_the_bore() {
    let source = source();
    let faces = source.faces.keys().copied().collect::<Vec<_>>();
    for height in [39. / 64., 89. / 64.] {
        let contact = with_sheet(&source, height, 0., false);
        validate(&contact).unwrap();
        let frozen = serde_json::to_vec(&contact).unwrap();
        let error = plan(
            &contact,
            &Operation::PartingCut {
                faces: faces.clone(),
                params: Box::new(params(1., 0.625)),
            },
        )
        .unwrap_err()
        .to_string();
        assert!(
            error.contains("exact cap contacts") || error.contains("CoplanarContact"),
            "{error}"
        );
        assert_eq!(frozen, serde_json::to_vec(&contact).unwrap());
        for gap in [-1. / 4194304., 1. / 4194304.] {
            let separate = with_sheet(&source, height, gap, false);
            let p = plan(
                &separate,
                &Operation::PartingCut {
                    faces: faces.clone(),
                    params: Box::new(params(1., 0.625)),
                },
            )
            .unwrap();
            let out = evaluate_reference(&p).unwrap();
            assert_eq!(p.output_roles["untouched"].len(), 1);
            retained(&separate, &out);
        }
        let bore = with_sheet(&source, height, 0., true);
        let p = plan(
            &bore,
            &Operation::PartingCut {
                faces: faces.clone(),
                params: Box::new(params(1., 0.625)),
            },
        )
        .unwrap();
        assert_eq!(p.output_roles["untouched"].len(), 1);
    }
}
