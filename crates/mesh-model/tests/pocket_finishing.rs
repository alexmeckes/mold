use mesh_model::{opening_rim::Profile as FinishProfile, pocket_finish::*, *};
use std::collections::{BTreeMap, BTreeSet};

fn evaluate(source: &PolyMesh, operation: Operation) -> (PolyMesh, OperationPlan) {
    let p = plan(source, &operation).unwrap();
    (evaluate_reference(&p).unwrap(), p)
}
fn fixture(profile: ProfileShape) -> (PolyMesh, FaceId, FaceId) {
    let (mut mesh, _) = evaluate(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [8., 6., 4.] }),
    );
    let top = select_faces_by_normal(&mesh, [0., 0., 1.], 0.999).unwrap()[0];
    let f = mesh.faces.get_mut(&top).unwrap();
    f.material = 7;
    f.shading = FaceShading::Smooth;
    mesh.game_attributes.uv1.insert(
        top,
        f.corner_uvs
            .iter()
            .map(|p| [2. * p[0], 3. * p[1]])
            .collect(),
    );
    mesh.game_attributes.colors.insert(
        top,
        f.corner_uvs
            .iter()
            .map(|p| [p[0], p[1], 0.25, 1.])
            .collect(),
    );
    let (mesh, p) = evaluate(
        &mesh,
        Operation::ProfilePocket {
            face: top,
            params: profile_pocket::Params {
                anchor: [0., 0., 2.],
                tangent: [1., 0., 0.],
                profile,
                termination: profile_pocket::Termination::Blind { depth: 1. },
                name: "pocket".into(),
            },
        },
    );
    (mesh, top, p.output_roles["floor"][0])
}
fn rectangle() -> ProfileShape {
    ProfileShape::Rectangle {
        center: [0.; 2],
        size: [2.; 2],
    }
}
fn params(boundary: Boundary, width: f32, segments: u32, profile: FinishProfile) -> Params {
    Params {
        boundary,
        width,
        segments,
        profile,
    }
}
fn mouth() -> Boundary {
    Boundary::Hole {
        name: "pocket".into(),
    }
}
fn finish(source: &PolyMesh, face: FaceId, p: Params) -> (PolyMesh, OperationPlan) {
    evaluate(source, Operation::PocketFinish { face, params: p })
}
fn volume(mesh: &PolyMesh) -> f64 {
    let t = triangulate(mesh).unwrap();
    t.mesh
        .triangles
        .iter()
        .map(|triangle| {
            let [a, b, c] = triangle.map(|i| t.mesh.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}

fn closed(mesh: &PolyMesh) {
    validate(mesh).unwrap();
    let mut incidence = BTreeMap::new();
    for f in mesh.faces.values() {
        for (a, b) in f.boundary_corner_pairs().unwrap() {
            let mut pair = [f.vertices[a], f.vertices[b]];
            let forward = pair[0] < pair[1];
            pair.sort();
            incidence.entry(pair).or_insert(Vec::new()).push(forward);
        }
    }
    assert!(incidence.values().all(|v| v.len() == 2 && v[0] != v[1]));
    spatial::reject_intersections(mesh).unwrap();
}

#[test]
fn chamfer_mouth_then_floor_has_independent_exact_volume_and_semantic_rings() {
    let (source, top, floor) = fixture(rectangle());
    let saved = source.clone();
    let (mouth_mesh, mp) = finish(
        &source,
        top,
        params(mouth(), 0.25, 1, FinishProfile::Chamfer),
    );
    assert_eq!(source, saved);
    closed(&mouth_mesh);
    let removal = 4. * 0.25f64.powi(2) + 4. / 3. * 0.25f64.powi(3);
    assert!((volume(&mouth_mesh) - (188. - removal)).abs() < 2e-6);
    for role in ["boundary", "wall_boundary"] {
        assert_eq!(mp.edge_roles[role].len(), 4);
        assert_eq!(mp.vertex_roles[role].len(), 4);
    }
    assert_eq!(mp.output_roles["finish_faces"].len(), 4);
    assert_eq!(mp.output_roles["modified_faces"].len(), 5);
    for v in &mp.vertex_roles["boundary"] {
        let p = mouth_mesh.vertices[v];
        assert_eq!(p[2], 2.);
        assert_eq!(p[0].abs(), 1.25);
        assert_eq!(p[1].abs(), 1.25);
    }
    for v in &mp.vertex_roles["wall_boundary"] {
        assert_eq!(mouth_mesh.vertices[v][2], 1.75);
    }
    let (out, fp) = finish(
        &mouth_mesh,
        floor,
        params(Boundary::Outer, 0.25, 1, FinishProfile::Chamfer),
    );
    closed(&out);
    let fill = 4. * 0.25f64.powi(2) - 4. / 3. * 0.25f64.powi(3);
    assert!((volume(&out) - (188. - removal + fill)).abs() < 2e-6);
    assert_eq!(out.faces[&floor].material, 7);
    for v in &fp.vertex_roles["boundary"] {
        let p = out.vertices[v];
        assert_eq!(p[2], 1.);
        assert_eq!(p[0].abs(), 0.75);
        assert_eq!(p[1].abs(), 0.75);
    }
    for v in &fp.vertex_roles["wall_boundary"] {
        assert_eq!(out.vertices[v][2], 1.25);
    }
}

#[test]
fn sampled_round_uses_quarter_circle_cross_section_and_expected_frustum_integrals() {
    let (source, top, floor) = fixture(rectangle());
    let width = 0.2f64;
    let segments = 8u32;
    let expected_delta = |outer: bool| {
        let mut delta = 0.;
        for s in 0..segments {
            let theta = |s| f64::from(s) / f64::from(segments) * std::f64::consts::FRAC_PI_2;
            let offset = |s| width * (1. - theta(s).sin());
            let z = |s| width * (1. - theta(s).cos());
            let sign = if outer { 1. } else { -1. };
            let (a, b) = (2. + sign * 2. * offset(s), 2. + sign * 2. * offset(s + 1));
            delta += (z(s + 1) - z(s)) * ((a * a + a * b + b * b) / 3. - 4.);
        }
        delta
    };
    let (mouth_mesh, mp) = finish(
        &source,
        top,
        params(mouth(), width as f32, segments, FinishProfile::Round),
    );
    assert!((volume(&mouth_mesh) - (188. - expected_delta(true))).abs() < 3e-6);
    assert_eq!(mp.output_roles["finish_faces"].len(), 32);
    let offset = width * (1. - 2f64.sqrt() / 2.);
    assert!(
        mouth_mesh
            .vertices
            .values()
            .any(|p| (f64::from(p[0]) - 1. - offset).abs() < 1e-6
                && (f64::from(p[2]) - 2. + offset).abs() < 1e-6)
    );
    let (out, _) = finish(
        &mouth_mesh,
        floor,
        params(
            Boundary::Outer,
            width as f32,
            segments,
            FinishProfile::Round,
        ),
    );
    closed(&out);
    assert!((volume(&out) - (188. - expected_delta(true) - expected_delta(false))).abs() < 5e-6);
}

#[test]
fn source_fields_remote_topology_and_shortened_rail_policies_survive() {
    let (mut source, top, floor) = fixture(rectangle());
    let remote = *source
        .edges
        .iter()
        .find(|(_, e)| e.vertices.iter().all(|v| source.vertices[v][2] == -2.))
        .unwrap()
        .0;
    source.edges.get_mut(&remote).unwrap().seam = true;
    source.edges.get_mut(&remote).unwrap().crease = 0.375;
    let (out, p) = finish(
        &source,
        top,
        params(mouth(), 0.125, 4, FinishProfile::Round),
    );
    let touched = p.output_roles["modified_faces"]
        .iter()
        .copied()
        .collect::<BTreeSet<_>>();
    for (&id, f) in &source.faces {
        if !touched.contains(&id) {
            assert_eq!(&out.faces[&id], f);
            assert_eq!(
                out.game_attributes.uv1.get(&id),
                source.game_attributes.uv1.get(&id)
            );
            assert_eq!(
                out.game_attributes.colors.get(&id),
                source.game_attributes.colors.get(&id)
            );
        }
    }
    assert_eq!(out.edges[&remote], source.edges[&remote]);
    assert_eq!(out.faces[&floor], source.faces[&floor]);
    for &id in &p.output_roles["modified_faces"] {
        assert_eq!(out.faces[&id].material, source.faces[&id].material);
        assert_eq!(out.faces[&id].shading, source.faces[&id].shading);
        if id == top {
            for (i, v) in out.faces[&id].vertices.iter().enumerate() {
                let pos = out.vertices[v];
                let uv = out.faces[&id].corner_uvs[i];
                assert!((uv[0] - (pos[0] + 4.) / 8.).abs() < 2e-6);
                assert!((uv[1] - (pos[1] + 3.) / 6.).abs() < 2e-6);
                let uv1 = out.game_attributes.uv1[&id][i];
                assert!((uv1[0] - 2. * uv[0]).abs() < 2e-6);
                assert!((uv1[1] - 3. * uv[1]).abs() < 2e-6);
                let color = out.game_attributes.colors[&id][i];
                assert!((color[0] - uv[0]).abs() < 2e-6);
                assert_eq!(color[3], 1.);
            }
        }
    }
    for &id in &p.output_roles["finish_faces"] {
        assert_eq!(out.faces[&id].material, 7);
        assert_eq!(out.game_attributes.uv1[&id], out.faces[&id].corner_uvs);
        assert_eq!(p.provenance[&id].len(), 2);
    }
    let shortened = out
        .edges
        .values()
        .filter(|e| {
            e.vertices.iter().any(|v| out.vertices[v][2] == 1.)
                && e.vertices.iter().any(|v| out.vertices[v][2] == 1.875)
        })
        .collect::<Vec<_>>();
    assert_eq!(shortened.len(), 4);
    assert!(shortened.iter().all(|e| e.crease == 1. && e.seam));
    assert!(
        p.edge_roles["boundary"]
            .iter()
            .all(|id| out.edges[id].crease == 0. && out.edges[id].seam)
    );
}

#[test]
fn concave_and_rotated_pockets_finish_as_closed_oriented_solids() {
    for shape in [
        rectangle(),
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
    ] {
        let (mut source, top, floor) = fixture(shape);
        for p in source.vertices.values_mut() {
            let [x, y, z] = *p;
            *p = [x, 0.8 * y - 0.6 * z, 0.6 * y + 0.8 * z];
        }
        let (out, _) = finish(
            &source,
            top,
            params(mouth(), 0.0625, 3, FinishProfile::Round),
        );
        let (out, _) = finish(
            &out,
            floor,
            params(Boundary::Outer, 0.0625, 1, FinishProfile::Chamfer),
        );
        closed(&out);
    }
}

#[test]
fn invalid_parameters_clearance_collisions_and_chart_ambiguity_reject_atomically() {
    let (source, top, floor) = fixture(rectangle());
    let saved = source.clone();
    for (face, p) in [
        (top, params(mouth(), 0., 1, FinishProfile::Chamfer)),
        (top, params(mouth(), f32::NAN, 1, FinishProfile::Chamfer)),
        (top, params(mouth(), 0.1, 0, FinishProfile::Round)),
        (top, params(mouth(), 0.1, 17, FinishProfile::Round)),
        (top, params(mouth(), 0.1, 2, FinishProfile::Chamfer)),
        (top, params(mouth(), 1., 1, FinishProfile::Chamfer)),
        (
            floor,
            params(Boundary::Outer, 1., 1, FinishProfile::Chamfer),
        ),
        (
            top,
            params(
                Boundary::Hole {
                    name: "missing".into(),
                },
                0.1,
                1,
                FinishProfile::Chamfer,
            ),
        ),
        (
            FaceId(u64::MAX),
            params(mouth(), 0.1, 1, FinishProfile::Chamfer),
        ),
    ] {
        assert!(plan(&source, &Operation::PocketFinish { face, params: p }).is_err());
        assert_eq!(source, saved);
    }
    let (out, _) = finish(&source, top, params(mouth(), 0.25, 4, FinishProfile::Round));
    assert!(
        plan(
            &out,
            &Operation::PocketFinish {
                face: floor,
                params: params(Boundary::Outer, 0.75, 4, FinishProfile::Round)
            }
        )
        .is_err()
    );
    let mut bad = source.clone();
    bad.faces.get_mut(&top).unwrap().corner_uvs[2] = [0.7, 0.8];
    assert!(
        plan(
            &bad,
            &Operation::PocketFinish {
                face: top,
                params: params(mouth(), 0.1, 1, FinishProfile::Chamfer)
            }
        )
        .unwrap_err()
        .to_string()
        .contains("affine")
    );
    let mut bad = source.clone();
    bad.game_attributes.uv1.remove(&floor);
    assert!(
        plan(
            &bad,
            &Operation::PocketFinish {
                face: floor,
                params: params(Boundary::Outer, 0.1, 1, FinishProfile::Chamfer)
            }
        )
        .is_err()
    );
    let mut far = source.clone();
    for p in far.vertices.values_mut() {
        p[0] += 100000.;
    }
    assert!(
        plan(
            &far,
            &Operation::PocketFinish {
                face: top,
                params: params(mouth(), 0.001, 1, FinishProfile::Chamfer)
            }
        )
        .unwrap_err()
        .to_string()
        .contains("rounding")
    );
}

#[test]
fn expansion_into_another_hole_is_rejected() {
    let (source, top, _) = fixture(rectangle());
    let (source, _) = evaluate(
        &source,
        Operation::ProfilePocket {
            face: top,
            params: profile_pocket::Params {
                anchor: [0., 0., 2.],
                tangent: [1., 0., 0.],
                profile: ProfileShape::Rectangle {
                    center: [1.6, 0.],
                    size: [1., 1.],
                },
                termination: profile_pocket::Termination::Blind { depth: 0.5 },
                name: "neighbor".into(),
            },
        },
    );
    let saved = source.clone();
    assert!(
        plan(
            &source,
            &Operation::PocketFinish {
                face: top,
                params: params(mouth(), 0.2, 1, FinishProfile::Chamfer)
            }
        )
        .is_err()
    );
    assert_eq!(source, saved);
}

#[test]
fn small_finish_width_cannot_hide_oblique_walls_and_thin_floor_offsets() {
    let (mut source, top, floor) = fixture(rectangle());
    let moved = source.faces[&floor].vertices.clone();
    for v in moved {
        source.vertices.get_mut(&v).unwrap()[0] += 0.000001;
    }
    validate(&source).unwrap();
    let saved = source.clone();
    let error = plan(
        &source,
        &Operation::PocketFinish {
            face: top,
            params: params(mouth(), 0.0001, 1, FinishProfile::Chamfer),
        },
    )
    .unwrap_err();
    assert!(error.to_string().contains("perpendicular"), "{error}");
    assert_eq!(source, saved);
    let (source, _, floor) = fixture(ProfileShape::Rectangle {
        center: [0.; 2],
        size: [2., 0.125],
    });
    let error = plan(
        &source,
        &Operation::PocketFinish {
            face: floor,
            params: params(Boundary::Outer, 0.0625, 1, FinishProfile::Chamfer),
        },
    )
    .unwrap_err();
    assert!(error.to_string().contains("collapses"), "{error}");
}

#[test]
fn integrated_panel_lip_both_edges_compose_and_keep_cover_gasket_geometry_exact() {
    let (mesh, _) = evaluate(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [6., 4., 1.] }),
    );
    let top = select_faces_by_normal(&mesh, [0., 0., 1.], 0.999).unwrap()[0];
    let exit = select_faces_by_normal(&mesh, [0., 0., -1.], 0.999).unwrap()[0];
    let (source, p) = evaluate(
        &mesh,
        Operation::IntegratedPanelSeat {
            face: top,
            params: integrated_panel::Params {
                anchor: [0., 0., 0.5],
                tangent: [1., 0., 0.],
                profile: ProfileShape::Rectangle {
                    center: [0.; 2],
                    size: [3., 2.],
                },
                exit_face: exit,
                recess_depth: 0.25,
                lip_width: 0.2,
                gap: 0.05,
                cover_thickness: 0.125,
                part_spacing: 2.,
                material: 2,
                gasket: Some(panel_seat::Gasket {
                    width: 0.075,
                    thickness: 0.03125,
                    material: 3,
                }),
            },
        },
    );
    let lip = p.output_roles["lip"][0];
    let hole = source.faces[&lip].hole_names[0].clone();
    let (out, _) = finish(
        &source,
        lip,
        params(Boundary::Outer, 0.03125, 4, FinishProfile::Round),
    );
    let (out, _) = finish(
        &out,
        lip,
        params(
            Boundary::Hole { name: hole },
            0.03125,
            1,
            FinishProfile::Chamfer,
        ),
    );
    closed(&out);
    for id in p.output_roles["cover"]
        .iter()
        .chain(&p.output_roles["gasket"])
    {
        assert_eq!(out.faces[id], source.faces[id]);
        for v in &source.faces[id].vertices {
            assert_eq!(out.vertices[v], source.vertices[v]);
        }
    }
    let f = &out.faces[&lip];
    let outer = f.rings().unwrap()[0]
        .iter()
        .map(|v| out.vertices[v][0].abs())
        .fold(0f32, f32::max);
    let inner = f.rings().unwrap()[1]
        .iter()
        .map(|v| out.vertices[v][0].abs())
        .fold(0f32, f32::max);
    assert!(outer - inner > 0.075);
    let rings = f.rings().unwrap();
    let extents = |ring: &[VertexId]| {
        [0, 1].map(|axis| {
            ring.iter()
                .map(|v| out.vertices[v][axis].abs())
                .fold(0f32, f32::max)
        })
    };
    let outer = extents(rings[0]);
    let inner = extents(rings[1]);
    for face in &p.output_roles["gasket"] {
        for vertex in &source.faces[face].vertices {
            let [x, y, _] = source.vertices[vertex];
            assert!(x.abs() < outer[0] && y.abs() < outer[1]);
            assert!(x.abs() > inner[0] || y.abs() > inner[1]);
        }
    }
    assert!(
        plan(
            &out,
            &Operation::PocketFinish {
                face: lip,
                params: params(Boundary::Outer, 0.2, 1, FinishProfile::Chamfer)
            }
        )
        .is_err()
    );
}
