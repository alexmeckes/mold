use mesh_model::*;
use std::collections::BTreeMap;
fn cube() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [8., 6., 4.] }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn top(m: &PolyMesh) -> FaceId {
    select_normal(m, [0., 0., 1.], 0.999).unwrap()[0]
}
fn params(profile: ProfileShape) -> raised_profile::Params {
    raised_profile::Params {
        anchor: [0., 0., 2.],
        tangent: [1., 0., 0.],
        profile,
        height: 1.5,
        name: "pad".into(),
    }
}
fn rectangle() -> ProfileShape {
    ProfileShape::Rectangle {
        center: [0.; 2],
        size: [2., 2.],
    }
}
fn run(m: &PolyMesh, p: raised_profile::Params) -> Result<OperationPlan, ModelError> {
    plan(
        m,
        &Operation::RaisedProfile {
            face: top(m),
            params: p,
        },
    )
}
fn volume(m: &PolyMesh) -> f64 {
    let t = triangulate(m).unwrap();
    t.mesh
        .triangles
        .iter()
        .map(|tri| {
            let [a, b, c] = tri.map(|i| t.mesh.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
fn closed(m: &PolyMesh) {
    validate(m).unwrap();
    let mut edges = BTreeMap::new();
    for f in m.faces.values() {
        for (a, b) in f.boundary_corner_pairs().unwrap() {
            let (a, b) = (f.vertices[a], f.vertices[b]);
            let mut k = [a, b];
            k.sort();
            edges.entry(k).or_insert(Vec::new()).push(a < b);
        }
    }
    assert!(edges.values().all(|v| v.len() == 2 && v[0] != v[1]));
}
#[test]
fn pad_and_concave_tab_add_expected_volume_with_closed_integrated_topology() {
    for (profile, area) in [
        (rectangle(), 4.),
        (
            ProfileShape::Polygon {
                points: vec![
                    [-2., -1.],
                    [2., -1.],
                    [2., 1.],
                    [0., 1.],
                    [0., 0.],
                    [-2., 0.],
                ],
            },
            6.,
        ),
    ] {
        let m = cube();
        let before = m.clone();
        let p = run(&m, params(profile)).unwrap();
        let out = evaluate_reference(&p).unwrap();
        closed(&out);
        assert!((volume(&out) - (192. + area * 1.5)).abs() < 1e-6);
        assert_eq!(m, before);
        assert_eq!(p.output_roles["rim"], vec![top(&m)]);
        assert_eq!(p.output_roles["cap"].len(), 1);
        assert_eq!(p.edge_roles["cap"].len(), p.output_roles["walls"].len());
        for (&id, f) in &m.faces {
            if id != top(&m) {
                assert_eq!(&out.faces[&id], f);
            }
        }
        for (&id, e) in &m.edges {
            assert_eq!(&out.edges[&id], e);
        }
        for id in p.edge_roles["cap"].iter().chain(&p.edge_roles["rim"]) {
            assert!(out.edges[id].seam);
            assert_eq!(out.edges[id].crease, 1.);
        }
    }
}
#[test]
fn affine_fields_cap_shading_wall_charts_and_provenance_survive() {
    let mut m = cube();
    let face = top(&m);
    m.faces.get_mut(&face).unwrap().material = 7;
    m.faces.get_mut(&face).unwrap().shading = FaceShading::Smooth;
    m.game_attributes
        .uv1
        .insert(face, vec![[0., 0.], [2., 0.], [2., 2.], [0., 2.]]);
    m.game_attributes.colors.insert(
        face,
        vec![
            [0., 0., 0., 1.],
            [1., 0., 0., 1.],
            [1., 1., 0., 1.],
            [0., 1., 0., 1.],
        ],
    );
    let p = run(&m, params(rectangle())).unwrap();
    let out = evaluate_reference(&p).unwrap();
    closed(&out);
    let cap = p.output_roles["cap"][0];
    let f = &out.faces[&cap];
    assert_eq!(f.material, 7);
    assert_eq!(f.shading, FaceShading::Smooth);
    for (i, v) in f.vertices.iter().enumerate() {
        let x = out.vertices[v];
        let uv = f.corner_uvs[i];
        assert!((uv[0] - (x[0] + 4.) / 8.).abs() < 1e-6);
        assert!((uv[1] - (x[1] + 3.) / 6.).abs() < 1e-6);
        assert!((out.game_attributes.uv1[&cap][i][0] - 2. * uv[0]).abs() < 1e-6);
        assert!((out.game_attributes.colors[&cap][i][0] - uv[0]).abs() < 1e-6);
        assert_eq!(x[2], 3.5);
    }
    assert_eq!(
        &out.faces[&face].corner_uvs[..4],
        &m.faces[&face].corner_uvs
    );
    for id in &p.output_roles["walls"] {
        assert_eq!(out.faces[id].shading, FaceShading::Flat);
        assert_eq!(out.game_attributes.uv1[id], out.faces[id].corner_uvs);
        assert_eq!(p.provenance[id], vec![face]);
    }
}
#[test]
fn containment_existing_holes_nonaffine_fields_and_invalid_heights_reject_without_mutation() {
    let m = cube();
    let before = m.clone();
    for height in [0., -1., f32::NAN, f32::INFINITY] {
        let mut p = params(rectangle());
        p.height = height;
        assert!(run(&m, p).is_err());
    }
    for center in [[3., 0.], [4., 0.], [0., 3.]] {
        let p = params(ProfileShape::Rectangle {
            center,
            size: [2., 2.],
        });
        assert!(run(&m, p).is_err());
    }
    let first = run(&m, params(rectangle())).unwrap();
    let out = evaluate_reference(&first).unwrap();
    let mut p = params(rectangle());
    p.name = "overlap".into();
    assert!(
        plan(
            &out,
            &Operation::RaisedProfile {
                face: top(&m),
                params: p
            }
        )
        .is_err()
    );
    let mut bad = m.clone();
    bad.faces.get_mut(&top(&m)).unwrap().corner_uvs[0][0] += 0.2;
    assert!(run(&bad, params(rectangle())).is_err());
    assert_eq!(m, before);
}
#[test]
fn successive_disjoint_pads_and_a_pad_on_a_pocket_floor_remain_integrated() {
    let m = cube();
    let face = top(&m);
    let pocket = profile_pocket::Params {
        anchor: [0., 0., 2.],
        tangent: [1., 0., 0.],
        profile: ProfileShape::Rectangle {
            center: [0.; 2],
            size: [6., 4.],
        },
        termination: profile_pocket::Termination::Blind { depth: 1. },
        name: "recess".into(),
    };
    let p = plan(
        &m,
        &Operation::ProfilePocket {
            face,
            params: pocket,
        },
    )
    .unwrap();
    let floor = p.output_roles["floor"][0];
    let m = evaluate_reference(&p).unwrap();
    let mut p = params(rectangle());
    p.height = 0.5;
    let p = plan(
        &m,
        &Operation::RaisedProfile {
            face: floor,
            params: p,
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    closed(&out);
    assert!((volume(&out) - 170.).abs() < 1e-6);
    let mut m = cube();
    let face = top(&m);
    for (name, x) in [("left", -2.), ("right", 2.)] {
        let mut p = params(rectangle());
        p.name = name.into();
        p.profile = ProfileShape::Rectangle {
            center: [x, 0.],
            size: [1., 2.],
        };
        let p = plan(&m, &Operation::RaisedProfile { face, params: p }).unwrap();
        m = evaluate_reference(&p).unwrap();
    }
    closed(&m);
    assert!((volume(&m) - 198.).abs() < 1e-6);
}
#[test]
fn tilted_support_uses_outward_normal_and_dimension_relative_precision_is_bounded() {
    for (sin, cos) in [(1., 0.), (0.6, 0.8)] {
        let mut m = cube();
        let face = top(&m);
        for p in m.vertices.values_mut() {
            let [x, y, z] = *p;
            *p = [x, cos * y - sin * z, sin * y + cos * z];
        }
        let before = volume(&m);
        let mut p = params(rectangle());
        p.anchor = [0., -2. * sin, 2. * cos];
        let p = plan(&m, &Operation::RaisedProfile { face, params: p }).unwrap();
        let out = evaluate_reference(&p).unwrap();
        closed(&out);
        assert!((volume(&out) - before - 6.).abs() < 4e-6);
        for v in &p.vertex_roles["cap"] {
            let x = out.vertices[v];
            assert!(((-sin * x[1] + cos * x[2]) - 3.5).abs() < 1e-6);
        }
    }
    let mut m = cube();
    let face = top(&m);
    for x in m.vertices.values_mut() {
        x[0] += 1_000_000.;
    }
    let mut p = params(ProfileShape::Rectangle {
        center: [0.; 2],
        size: [0.2, 0.2],
    });
    p.anchor = [1_000_000., 0., 2.];
    p.height = 0.1;
    let before = m.clone();
    assert!(plan(&m, &Operation::RaisedProfile { face, params: p }).is_err());
    assert_eq!(m, before);
}
fn merge(mut a: PolyMesh, b: PolyMesh) -> PolyMesh {
    let offset = a.next_id;
    for (id, p) in b.vertices {
        a.vertices.insert(VertexId(id.0 + offset), p);
    }
    for (id, mut f) in b.faces {
        for v in &mut f.vertices {
            v.0 += offset;
        }
        a.faces.insert(FaceId(id.0 + offset), f);
    }
    for (id, mut e) in b.edges {
        for v in &mut e.vertices {
            v.0 += offset;
        }
        a.edges.insert(EdgeId(id.0 + offset), e);
    }
    a.next_id += b.next_id;
    a
}
#[test]
fn raised_volume_rejects_crossing_and_wholly_swallowed_remote_shells() {
    for center_x in [0., 0.9] {
        let mut obstacle = cube();
        for p in obstacle.vertices.values_mut() {
            p[0] = p[0] / 16. + center_x;
            p[1] /= 12.;
            p[2] = p[2] / 8. + 2.75;
        }
        let source = cube();
        let face = top(&source);
        let m = merge(source, obstacle);
        closed(&m);
        let saved = m.clone();
        let failure = plan(
            &m,
            &Operation::RaisedProfile {
                face,
                params: params(rectangle()),
            },
        );
        assert!(failure.is_err(), "remote shell at x={center_x} must reject");
        assert_eq!(m, saved);
    }
}
