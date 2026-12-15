use mesh_model::{
    shell_finish::{RimProfile, ShellParams},
    *,
};
use std::collections::BTreeSet;
fn source() -> PolyMesh {
    let profile =
        serde_json::from_str(include_str!("fixtures/shell-two-port.profile.json")).unwrap();
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Profile { profile }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn p(rim: RimProfile) -> ShellParams {
    ShellParams {
        thickness: 0.25,
        material: 7,
        rim,
    }
}
fn volume(m: &PolyMesh) -> f64 {
    let derived = triangulate(m).unwrap();
    derived
        .mesh
        .triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| derived.mesh.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
fn expected(rim: &RimProfile, outer_width: f64) -> (f64, usize) {
    let (w, segments, round) = match rim {
        RimProfile::Straight => (0., 0, false),
        RimProfile::Chamfer { width } => (f64::from(*width), 1, false),
        RimProfile::Round { width, segments } => (f64::from(*width), *segments, true),
    };
    let mut top = vec![(0., w)];
    if w == 0. {
        top.push((0.25, 0.));
    } else {
        for j in 1..=segments {
            let theta = std::f64::consts::PI * f64::from(j) / (2. * f64::from(segments));
            top.push(if round {
                (w * (1. - theta.cos()), w * (1. - theta.sin()))
            } else {
                (w, 0.)
            });
        }
        let bottom = top
            .iter()
            .rev()
            .map(|&(z, s)| (0.25 - z, s))
            .collect::<Vec<_>>();
        top.extend(bottom);
    }
    let area = |s: f64| {
        (outer_width - 2. * s) * (5. - 2. * s)
            - (2. + 2. * s) * (1. + 2. * s)
            - (1. + 2. * s).powi(2)
    };
    (
        top.windows(2)
            .map(|q| {
                (q[1].0 - q[0].0)
                    * (area(q[0].1) + 4. * area((q[0].1 + q[1].1) / 2.) + area(q[1].1))
                    / 6.
            })
            .sum(),
        top.len(),
    )
}
fn op(faces: Vec<FaceId>, params: ShellParams) -> Operation {
    Operation::ShellHoledSheet { faces, params }
}
#[test]
fn logical_two_port_shell_matches_frozen_triangulation_workaround_and_independent_volumes() {
    let source = source();
    let face = *source.faces.keys().next().unwrap();
    assert_eq!(source.faces[&face].hole_names, vec!["switch", "lead"]);
    assert_eq!(
        face_triangles(&source, &source.faces[&face]).unwrap().len(),
        14
    );
    let before = serde_json::to_vec(&source).unwrap();
    for rim in [
        RimProfile::Straight,
        RimProfile::Chamfer { width: 0.0625 },
        RimProfile::Round {
            width: 0.0625,
            segments: 3,
        },
    ] {
        let params = p(rim.clone());
        let old = shell_finish::finish(&source, &[face], &params)
            .err()
            .expect("legacy accepted holes");
        assert!(old.to_string().contains("without polygon holes"));
        let planned = plan(&source, &op(vec![face], params.clone())).unwrap();
        let out = evaluate_reference(&planned).unwrap();
        validate(&out).unwrap();
        assert!(planned.literal_positions);
        let (wanted, levels) = expected(&rim, 8.);
        assert!((volume(&out) - wanted).abs() < 2e-6);
        assert_eq!(out.faces.len(), 2 + 12 * (levels - 1));
        assert_eq!(out.vertices.len(), 12 * levels);
        assert_eq!(out.edges.len(), 12 * (2 * levels - 1));
        assert_eq!(
            out.faces
                .values()
                .filter(|f| !f.hole_starts.is_empty())
                .count(),
            2
        );
        assert_eq!(planned.output_roles["front"], vec![face]);
        assert_eq!(planned.output_roles["back"].len(), 1);
        assert_eq!(
            planned.output_roles["hole_rims.switch"].len(),
            4 * (levels - 1)
        );
        assert_eq!(
            planned.output_roles["hole_rims.lead"].len(),
            4 * (levels - 1)
        );
        assert_eq!(planned.output_roles["hole_rims"].len(), 8 * (levels - 1));
        assert_eq!(planned.output_roles["other_rims"].len(), 4 * (levels - 1));
        assert!(planned.output_roles["untouched"].is_empty());
        let triangulated = evaluate_reference(
            &plan(&source, &Operation::TriangulateFaces { faces: vec![face] }).unwrap(),
        )
        .unwrap();
        let legacy = shell_finish::finish(
            &triangulated,
            &triangulated.faces.keys().copied().collect::<Vec<_>>(),
            &params,
        )
        .unwrap();
        assert!((volume(&legacy.mesh) - wanted).abs() < 2e-6);
        assert_eq!(
            out.vertices
                .values()
                .map(|p| p.map(f32::to_bits))
                .collect::<BTreeSet<_>>(),
            legacy
                .mesh
                .vertices
                .values()
                .map(|p| p.map(f32::to_bits))
                .collect::<BTreeSet<_>>()
        );
        let all_other = shell_finish::finish_holed_sheet(
            &triangulated,
            &triangulated.faces.keys().copied().collect::<Vec<_>>(),
            &params,
        )
        .unwrap();
        assert!(all_other.roles["hole_rims"].is_empty());
        assert_eq!(all_other.roles["other_rims"], all_other.roles["rim"]);
    }
    assert_eq!(before, serde_json::to_vec(&source).unwrap());
}
fn key(mut pair: [VertexId; 2]) -> [VertexId; 2] {
    pair.sort();
    pair
}
fn vertex(m: &mut PolyMesh, point: [f32; 3]) -> VertexId {
    let id = VertexId(m.next_id);
    m.next_id += 1;
    m.vertices.insert(id, point);
    id
}
fn face(m: &mut PolyMesh, vertices: Vec<VertexId>) -> FaceId {
    let id = FaceId(m.next_id);
    m.next_id += 1;
    let n = vertices.len();
    m.faces.insert(
        id,
        PolyFace {
            vertices,
            corner_uvs: vec![[0.; 2]; n],
            material: 3,
            quad_diagonal: None,
            shading: FaceShading::Flat,
            hole_starts: vec![],
            hole_names: vec![],
        },
    );
    let existing = m
        .edges
        .values()
        .map(|e| key(e.vertices))
        .collect::<BTreeSet<_>>();
    let mut wanted = BTreeSet::new();
    for f in m.faces.values() {
        for (a, b) in f.boundary_corner_pairs().unwrap() {
            wanted.insert(key([f.vertices[a], f.vertices[b]]));
        }
    }
    for pair in wanted.difference(&existing) {
        let id = EdgeId(m.next_id);
        m.next_id += 1;
        m.edges.insert(
            id,
            PolyEdge {
                vertices: *pair,
                seam: false,
                crease: 0.,
            },
        );
    }
    id
}
fn at(m: &PolyMesh, p: [f32; 3]) -> VertexId {
    *m.vertices.iter().find(|(_, q)| **q == p).unwrap().0
}
#[test]
fn connected_planar_neighbor_retains_holed_front_and_uses_only_exposed_physical_rims() {
    let mut source = source();
    let first = *source.faces.keys().next().unwrap();
    let a = at(&source, [4., 2.5, 0.]);
    let b = at(&source, [4., -2.5, 0.]);
    let c = vertex(&mut source, [6., -2.5, 0.]);
    let d = vertex(&mut source, [6., 2.5, 0.]);
    let second = face(&mut source, vec![a, b, c, d]);
    validate(&source).unwrap();
    for rim in [
        RimProfile::Straight,
        RimProfile::Chamfer { width: 0.0625 },
        RimProfile::Round {
            width: 0.0625,
            segments: 3,
        },
    ] {
        let (wanted, levels) = expected(&rim, 10.);
        let planned = plan(&source, &op(vec![first, second], p(rim))).unwrap();
        let out = evaluate_reference(&planned).unwrap();
        validate(&out).unwrap();
        assert_eq!(planned.output_roles["front"], vec![first, second]);
        assert_eq!(planned.output_roles["back"].len(), 2);
        assert_eq!(planned.output_roles["other_rims"].len(), 6 * (levels - 1));
        assert_eq!(planned.output_roles["hole_rims"].len(), 8 * (levels - 1));
        assert_eq!(
            out.faces[&first].hole_names,
            source.faces[&first].hole_names
        );
        assert!((volume(&out) - wanted).abs() < 2e-6);
    }
}
#[test]
fn back_reverses_each_ring_and_every_corner_payload_without_signed_zero_loss() {
    let mut source = source();
    let front = *source.faces.keys().next().unwrap();
    for p in source.vertices.values_mut() {
        p[2] = -0.;
    }
    let n = source.faces[&front].vertices.len();
    for (i, uv) in source
        .faces
        .get_mut(&front)
        .unwrap()
        .corner_uvs
        .iter_mut()
        .enumerate()
    {
        *uv = [if i == 0 { -0. } else { i as f32 / 16. }, 0.5];
    }
    source.game_attributes.uv1.insert(
        front,
        (0..n)
            .map(|i| [if i == 0 { -0. } else { i as f32 / 16. }, 0.25])
            .collect(),
    );
    source.game_attributes.colors.insert(
        front,
        (0..n)
            .map(|i| [if i == 0 { -0. } else { i as f32 / 16. }, 0.25, 0.75, 1.])
            .collect(),
    );
    for e in source.edges.values_mut() {
        e.vertices.reverse();
        e.crease = 0.375;
    }
    let planned = plan(&source, &op(vec![front], p(RimProfile::Straight))).unwrap();
    let out = evaluate_reference(&planned).unwrap();
    let back = planned.output_roles["back"][0];
    assert_eq!(
        serde_json::to_vec(&source.faces[&front]).unwrap(),
        serde_json::to_vec(&out.faces[&front]).unwrap()
    );
    for (&id, p) in &source.vertices {
        assert_eq!(p.map(f32::to_bits), out.vertices[&id].map(f32::to_bits));
    }
    let order = source.faces[&front]
        .ring_ranges()
        .unwrap()
        .iter()
        .flat_map(|r| r.clone().rev())
        .collect::<Vec<_>>();
    for (i, &old) in order.iter().enumerate() {
        assert_eq!(
            out.faces[&back].corner_uvs[i].map(f32::to_bits),
            source.faces[&front].corner_uvs[old].map(f32::to_bits)
        );
        assert_eq!(
            out.game_attributes.uv1[&back][i].map(f32::to_bits),
            source.game_attributes.uv1[&front][old].map(f32::to_bits)
        );
        assert_eq!(
            out.game_attributes.colors[&back][i].map(f32::to_bits),
            source.game_attributes.colors[&front][old].map(f32::to_bits)
        );
        let oldp = source.vertices[&source.faces[&front].vertices[old]];
        let q = out.vertices[&out.faces[&back].vertices[i]];
        assert_eq!(
            [q[0].to_bits(), q[1].to_bits()],
            [oldp[0].to_bits(), oldp[1].to_bits()]
        );
        assert_eq!(q[2], -0.25);
    }
    assert_eq!(out.faces[&back].hole_starts, vec![4, 8]);
    assert_eq!(out.faces[&back].hole_names, vec!["switch", "lead"]);
    for id in &planned.output_roles["rim"] {
        let parent = planned.provenance[id][0];
        let old = &source.game_attributes.colors[&parent];
        for c in &out.game_attributes.colors[id] {
            assert!(
                old.iter()
                    .any(|v| v.map(f32::to_bits) == c.map(f32::to_bits))
            );
        }
    }
}
#[track_caller]
fn rejected(m: &PolyMesh, faces: Vec<FaceId>, params: ShellParams) -> ModelError {
    let before = serde_json::to_vec(m).unwrap();
    let e = plan(m, &op(faces, params))
        .err()
        .expect("invalid shell admitted");
    assert_eq!(before, serde_json::to_vec(m).unwrap());
    e
}
#[test]
fn declared_hole_partial_fill_and_incomplete_target_reject_while_repeated_names_group() {
    let mut filled = source();
    let front = *filled.faces.keys().next().unwrap();
    let a = at(&filled, [-3., 0.5, 0.]);
    let b = at(&filled, [-3., -0.5, 0.]);
    let c = vertex(&mut filled, [-2., 0., 0.]);
    let added = face(&mut filled, vec![a, b, c]);
    validate(&filled).unwrap();
    let e = rejected(&filled, vec![front, added], p(RimProfile::Straight));
    assert!(e.to_string().contains("wholly exposed"), "{e}");
    rejected(&filled, vec![front], p(RimProfile::Straight));
    let mut grouped = source();
    let copy = grouped.clone();
    let shift = grouped.next_id;
    for (&id, p) in &copy.vertices {
        grouped
            .vertices
            .insert(VertexId(id.0 + shift), [p[0] + 12., p[1], p[2]]);
    }
    for (&id, f) in &copy.faces {
        let mut f = f.clone();
        for v in &mut f.vertices {
            v.0 += shift;
        }
        grouped.faces.insert(FaceId(id.0 + shift), f);
    }
    for (&id, e) in &copy.edges {
        let mut e = e.clone();
        for v in &mut e.vertices {
            v.0 += shift;
        }
        grouped.edges.insert(EdgeId(id.0 + shift), e);
    }
    grouped.next_id = 2 * shift;
    validate(&grouped).unwrap();
    let out = shell_finish::finish_holed_sheet(
        &grouped,
        &grouped.faces.keys().copied().collect::<Vec<_>>(),
        &p(RimProfile::Straight),
    )
    .unwrap();
    assert_eq!(out.roles["hole_rims.switch"].len(), 8);
    assert_eq!(out.roles["hole_rims.lead"].len(), 8);
    assert_eq!(out.roles["other_rims"].len(), 8);
    let source = source();
    let id = *source.faces.keys().next().unwrap();
    for params in [
        ShellParams {
            thickness: 0.,
            ..p(RimProfile::Straight)
        },
        p(RimProfile::Chamfer { width: 0.25 }),
        p(RimProfile::Round {
            width: 0.0625,
            segments: 17,
        }),
        p(RimProfile::Chamfer { width: 0.5 }),
    ] {
        rejected(&source, vec![id], params);
    }
}
fn protected_box(source: &PolyMesh, center: [f32; 3], size: [f32; 3]) -> PolyMesh {
    let box_mesh = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size }),
        )
        .unwrap(),
    )
    .unwrap();
    let mut m = source.clone();
    let shift = m.next_id;
    for (&id, p) in &box_mesh.vertices {
        m.vertices.insert(
            VertexId(id.0 + shift),
            std::array::from_fn(|k| p[k] + center[k]),
        );
    }
    for (&id, f) in &box_mesh.faces {
        let mut f = f.clone();
        for v in &mut f.vertices {
            v.0 += shift;
        }
        f.material = 53;
        m.faces.insert(FaceId(id.0 + shift), f);
    }
    for (&id, e) in &box_mesh.edges {
        let mut e = e.clone();
        for v in &mut e.vertices {
            v.0 += shift;
        }
        m.edges.insert(EdgeId(id.0 + shift), e);
    }
    m.next_id = shift + box_mesh.next_id;
    m
}
#[test]
fn protected_geometry_keeps_all_records_and_back_contact_still_rejects() {
    let base = source();
    let selected = base.faces.keys().copied().collect::<Vec<_>>();
    let mut m = protected_box(&base, [20., 0., 0.], [1.; 3]);
    let protected = m
        .faces
        .keys()
        .filter(|id| !base.faces.contains_key(*id))
        .copied()
        .collect::<BTreeSet<_>>();
    let vertices = protected
        .iter()
        .flat_map(|id| m.faces[id].vertices.iter().copied())
        .collect::<BTreeSet<_>>();
    for id in &protected {
        let f = m.faces.get_mut(id).unwrap();
        f.corner_uvs[0][0] = -0.;
        m.game_attributes.uv1.insert(*id, vec![[-0., 0.25]; 4]);
        m.game_attributes
            .colors
            .insert(*id, vec![[0.125, 0.25, 0.75, 1.]; 4]);
    }
    for e in m.edges.values_mut() {
        if e.vertices.iter().all(|v| vertices.contains(v)) {
            e.vertices.reverse();
            e.seam = true;
            e.crease = -0.;
        }
    }
    validate(&m).unwrap();
    let planned = plan(
        &m,
        &op(
            selected.clone(),
            p(RimProfile::Round {
                width: 0.0625,
                segments: 3,
            }),
        ),
    )
    .unwrap();
    let out = evaluate_reference(&planned).unwrap();
    assert_eq!(
        planned.output_roles["untouched"],
        protected.iter().copied().collect::<Vec<_>>()
    );
    for id in &protected {
        assert_eq!(
            serde_json::to_vec(&m.faces[id]).unwrap(),
            serde_json::to_vec(&out.faces[id]).unwrap()
        );
        assert_eq!(
            serde_json::to_vec(&m.game_attributes.uv1[id]).unwrap(),
            serde_json::to_vec(&out.game_attributes.uv1[id]).unwrap()
        );
        assert_eq!(m.game_attributes.colors[id], out.game_attributes.colors[id]);
    }
    for id in &vertices {
        assert_eq!(
            m.vertices[id].map(f32::to_bits),
            out.vertices[id].map(f32::to_bits)
        );
    }
    for (&id, e) in &m.edges {
        if e.vertices.iter().all(|v| vertices.contains(v)) {
            assert_eq!(
                serde_json::to_vec(e).unwrap(),
                serde_json::to_vec(&out.edges[&id]).unwrap()
            );
        }
    }
    let contact = protected_box(&base, [0., 1.5, -0.3125], [0.5, 0.5, 0.375]);
    validate(&contact).unwrap();
    let error = rejected(&contact, selected, p(RimProfile::Straight));
    assert!(
        error.to_string().contains("contact") || error.to_string().contains("intersection"),
        "{error}"
    );
    let mut invalid = p(RimProfile::Chamfer { width: 0.5 });
    invalid.thickness = 1.;
    rejected(&base, base.faces.keys().copied().collect(), invalid);
}

#[test]
fn rounded_back_skin_cannot_hide_contact_with_a_protected_triangle() {
    let mut sheet = source();
    for p in sheet.vertices.values_mut() {
        p[2] = 8.;
    }
    let selected = sheet.faces.keys().copied().collect::<Vec<_>>();
    let thickness = 0.1_f32;
    let ideal_z = 8. - f64::from(thickness);
    let rounded_z = ideal_z as f32;
    let lower_z = rounded_z.next_down();
    assert!(f64::from(lower_z) < ideal_z && ideal_z < f64::from(rounded_z));
    // Only the apex reaches the represented skin's height, outside x=4.
    // At the unrounded back height the triangle enters the housing footprint.
    let fraction = (f64::from(rounded_z) - ideal_z) / f64::from(rounded_z - lower_z);
    assert!(4.015625 + (3.5 - 4.015625) * fraction < 4.);
    let shell = op(
        selected,
        ShellParams {
            thickness,
            material: 7,
            rim: RimProfile::Straight,
        },
    );
    for (apex, expect_contact) in [(rounded_z, true), (lower_z, false)] {
        let mut src = sheet.clone();
        let points = [
            [4.015625, 0., apex],
            [3.5, -0.125, apex.next_down()],
            [3.5, 0.125, apex.next_down()],
        ];
        let ids = points.map(|p| vertex(&mut src, p));
        face(&mut src, ids.to_vec());
        validate(&src).unwrap();
        let result = plan(&src, &shell);
        if expect_contact {
            match result {
                Err(ModelError::Intersection { .. }) => {}
                Err(other) => panic!("unexpected shell rejection: {other}"),
                Ok(_) => panic!("intended back-skin contact must reject"),
            }
        } else {
            let output = evaluate_reference(&result.unwrap()).unwrap();
            validate(&output).unwrap();
        }
    }
}
