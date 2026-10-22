use mesh_model::*;
use std::collections::BTreeMap;
fn apply(m: &PolyMesh, op: Operation) -> PolyMesh {
    evaluate_reference(&plan(m, &op).unwrap()).unwrap()
}
fn fixture() -> PolyMesh {
    make_fixture(true)
}
fn make_fixture(segmented: bool) -> PolyMesh {
    let flat = apply(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Profile {
            profile: Profile {
                outer: ProfileShape::Rectangle {
                    center: [0.; 2],
                    size: [10., 8.],
                },
                holes: vec![ProfileHole {
                    name: "port".into(),
                    shape: ProfileShape::Slot {
                        center: [0.; 2],
                        length: 5.,
                        width: 2.,
                        segments: 3,
                    },
                }],
            },
        }),
    );
    let mut m = apply(
        &flat,
        Operation::ExtrudeProfile {
            face: *flat.faces.keys().next().unwrap(),
            height: 3.,
        },
    );
    // Pick any perpendicular rail and cut all bore walls into three bands.
    for (lo, hi, factor) in [(0., 3., 0.5), (0., 1.5, 0.5)] {
        if !segmented {
            break;
        }
        let edge = *m
            .edges
            .iter()
            .find(|(_, e)| {
                let a = m.vertices[&e.vertices[0]];
                let b = m.vertices[&e.vertices[1]];
                a[0] == b[0]
                    && a[1] == b[1]
                    && a[0].abs() < 4.
                    && a[1].abs() < 3.
                    && a[2].min(b[2]) == lo
                    && a[2].max(b[2]) == hi
            })
            .unwrap()
            .0;
        m = apply(&m, Operation::LoopCut { edge, factor });
    }
    for (&id, f) in &mut m.faces {
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| {
                let [x, y, z] = m.vertices[v];
                [x + z, y + 2. * z]
            })
            .collect();
        m.game_attributes.uv1.insert(
            id,
            f.corner_uvs
                .iter()
                .map(|uv| [2. * uv[0], 3. * uv[1]])
                .collect(),
        );
        m.game_attributes.colors.insert(
            id,
            f.vertices
                .iter()
                .map(|v| {
                    let [x, y, z] = m.vertices[v];
                    [(x + 5.) / 10., (y + 4.) / 8., z / 3., 1.]
                })
                .collect(),
        );
    }
    m
}
fn cap(m: &PolyMesh, z: f32) -> FaceId {
    *m.faces
        .iter()
        .find(|(_, f)| f.hole_names == ["port"] && f.vertices.iter().all(|v| m.vertices[v][2] == z))
        .unwrap()
        .0
}
fn op(face: FaceId, width: f32) -> Operation {
    Operation::EditedOpeningRim {
        face,
        hole: "port".into(),
        width,
        segments: 4,
        profile: opening_rim::Profile::Round,
        corners: opening_rim::Corners::Miter,
    }
}
fn closed(m: &PolyMesh) {
    validate(m).unwrap();
    let mut inc = BTreeMap::new();
    for f in m.faces.values() {
        for (a, b) in f.boundary_corner_pairs().unwrap() {
            let mut pair = [f.vertices[a], f.vertices[b]];
            pair.sort();
            *inc.entry(pair).or_insert(0) += 1;
        }
    }
    assert!(inc.values().all(|n| *n == 2));
}
#[test]
fn crossing_bands_then_finishing_opposite_mouth_preserves_far_faces_and_attributes() {
    let mut m = fixture();
    for e in m.edges.values_mut() {
        let [a, b] = e.vertices.map(|v| m.vertices[&v]);
        if a[0] == b[0] && a[1] == b[1] {
            e.seam = true;
        }
        if a[2] == 1.5 && b[2] == 1.5 {
            e.crease = 0.3;
        }
    }
    let retained_creases = m
        .edges
        .iter()
        .filter(|(_, e)| e.crease > 0.)
        .map(|(id, e)| (*id, e.clone()))
        .collect::<Vec<_>>();
    let top = cap(&m, 3.);
    let bottom = cap(&m, 0.);
    let first_plan = plan(&m, &op(bottom, 1.0)).unwrap();
    let first = evaluate_reference(&first_plan).unwrap();
    closed(&first);
    assert!(first.faces.len() < m.faces.len() + 32);
    assert_eq!(first.faces[&top], m.faces[&top]);
    let second_plan = plan(&first, &op(top, 0.4)).unwrap();
    let second = evaluate_reference(&second_plan).unwrap();
    closed(&second);
    for id in std::iter::once(&bottom).chain(first_plan.output_roles["rim_faces"].iter()) {
        assert_eq!(second.faces[id], first.faces[id]);
        assert_eq!(
            second.game_attributes.uv1[id],
            first.game_attributes.uv1[id]
        );
        assert_eq!(
            second.game_attributes.colors[id],
            first.game_attributes.colors[id]
        );
        for v in &first.faces[id].vertices {
            assert_eq!(second.vertices[v], first.vertices[v]);
        }
    }
    for id in &second_plan.output_roles["modified_faces"] {
        let f = &second.faces[id];
        for (i, v) in f.vertices.iter().enumerate() {
            let [x, y, z] = second.vertices[v];
            assert!((f.corner_uvs[i][0] - (x + z)).abs() < 1e-5);
            assert!((second.game_attributes.uv1[id][i][1] - 3. * (y + 2. * z)).abs() < 1e-5);
            assert!((second.game_attributes.colors[id][i][2] - z / 3.).abs() < 1e-5);
            assert_eq!(second.game_attributes.colors[id][i][3], 1.);
        }
    }
    for (id, e) in retained_creases {
        assert_eq!(second.edges[&id], e);
    }
    // Every surviving axial descendant retains its seam, including shortened rails.
    for e in second.edges.values() {
        let [a, b] = e.vertices.map(|v| second.vertices[&v]);
        if a[0] == b[0] && a[1] == b[1] && a[0].abs() < 4. && a[1].abs() < 3. {
            assert!(e.seam);
        }
    }
    for v in [op(top, 0.1), op(bottom, 0.1)] {
        assert!(plan(&second, &v).is_err());
    }
    assert!(plan(&first, &op(top, 2.1)).is_err());
    // Old shaped path remains deliberately restricted.
    assert!(
        plan(
            &m,
            &Operation::ShapedOpeningRim {
                face: top,
                hole: "port".into(),
                width: 0.1,
                segments: 4,
                profile: opening_rim::Profile::Round,
                corners: opening_rim::Corners::Miter
            }
        )
        .is_err()
    );
}
#[test]
fn protected_consumed_cuts_partial_channels_and_precision_reject_atomically() {
    let m = fixture();
    let face = cap(&m, 0.);
    let mut protected = m.clone();
    protected
        .edges
        .values_mut()
        .find(|e| e.vertices.iter().all(|v| protected.vertices[v][2] == 0.75))
        .unwrap()
        .crease = 0.5;
    assert!(plan(&protected, &op(face, 1.)).is_err());
    let mut partial = m.clone();
    partial.game_attributes.uv1.remove(&face);
    assert!(plan(&partial, &op(face, 1.)).is_err());
    for width in [0., -1., f32::NAN, f32::INFINITY, 3.] {
        assert!(plan(&m, &op(face, width)).is_err());
    }
    let mut far = m.clone();
    for p in far.vertices.values_mut() {
        p[0] += 1e6;
    }
    assert!(plan(&far, &op(face, 0.2)).is_err());
    assert_eq!(m, fixture());
}

#[test]
fn rotated_bands_finish_and_skewed_or_incomplete_bores_reject() {
    let mut m = fixture();
    let bottom = cap(&m, 0.);
    let top = cap(&m, 3.);
    for q in m.vertices.values_mut() {
        let [x, y, z] = q.map(f64::from);
        *q = [
            (0.6 * x - 0.8 * z + 7.) as f32,
            y as f32,
            (0.8 * x + 0.6 * z - 4.) as f32,
        ];
    }
    let first = apply(&m, op(bottom, 1.));
    let second = apply(&first, op(top, 0.4));
    closed(&second);
    let mut skew = fixture();
    let f = cap(&skew, 0.);
    for q in skew.vertices.values_mut() {
        if q[2] == 0.75 {
            q[0] += 0.01;
        }
    }
    assert!(plan(&skew, &op(f, 1.)).is_err());
    let mut missing = fixture();
    let f = cap(&missing, 0.);
    let id = *missing
        .faces
        .iter()
        .find(|(_, f)| {
            f.hole_names.is_empty()
                && f.vertices.iter().all(|v| missing.vertices[v][2] <= 0.75)
                && f.vertices.iter().any(|v| missing.vertices[v][2] == 0.75)
        })
        .unwrap()
        .0;
    missing.faces.remove(&id);
    assert!(plan(&missing, &op(f, 1.)).is_err());
    let mut renamed = fixture();
    let f = cap(&renamed, 0.);
    let other = cap(&renamed, 3.);
    renamed.faces.get_mut(&other).unwrap().hole_names[0] = "different".into();
    assert!(plan(&renamed, &op(f, 1.)).is_err());
}

#[test]
fn legacy_shaped_far_mouth_accepts_a_new_asymmetric_chamfer() {
    let m = make_fixture(false);
    let bottom = cap(&m, 0.);
    let top = cap(&m, 3.);
    let first_plan = plan(
        &m,
        &Operation::ShapedOpeningRim {
            face: bottom,
            hole: "port".into(),
            width: 0.3,
            segments: 4,
            profile: opening_rim::Profile::Round,
            corners: opening_rim::Corners::Miter,
        },
    )
    .unwrap();
    let first = evaluate_reference(&first_plan).unwrap();
    let mut chamfer = op(top, 0.6);
    if let Operation::EditedOpeningRim {
        profile, segments, ..
    } = &mut chamfer
    {
        *profile = opening_rim::Profile::Chamfer;
        *segments = 1;
    }
    let second = apply(&first, chamfer);
    closed(&second);
    for id in &first_plan.output_roles["rim_faces"] {
        assert_eq!(second.faces[id], first.faces[id]);
    }
}
