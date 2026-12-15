use mesh_model::{
    plane_trim::{self, KeepSide, Params, Plane},
    *,
};
use std::collections::{BTreeMap, BTreeSet};
fn source() -> PolyMesh {
    serde_json::from_str(include_str!(
        "fixtures/plane-trim-mixed-components.mesh.json"
    ))
    .unwrap()
}
fn selected(m: &PolyMesh) -> Vec<FaceId> {
    m.faces
        .iter()
        .filter_map(|(&id, f)| (f.material == 5).then_some(id))
        .collect()
}
fn params() -> Params {
    Params {
        plane: Plane {
            origin: [0., 0., 1.125],
            normal: [-0.25, 0.125, 1.],
        },
        keep: KeepSide::Negative,
        cap: true,
        material: 79,
        max_rounding_error: 1e-6,
    }
}
fn plan_trim(m: &PolyMesh, p: Params) -> Result<OperationPlan, ModelError> {
    let before = serde_json::to_vec(m).unwrap();
    let result = plan(
        m,
        &Operation::PlaneTrim {
            faces: selected(m),
            params: Box::new(p),
        },
    );
    assert_eq!(before, serde_json::to_vec(m).unwrap());
    result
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
fn preserved(source: &PolyMesh, out: &PolyMesh) {
    let selected = selected(source).into_iter().collect::<BTreeSet<_>>();
    let protected = source
        .faces
        .iter()
        .filter(|(id, _)| !selected.contains(*id))
        .map(|(&id, f)| (id, f))
        .collect::<BTreeMap<_, _>>();
    let vertices = protected
        .values()
        .flat_map(|f| f.vertices.iter().copied())
        .collect::<BTreeSet<_>>();
    for (&id, f) in &protected {
        assert_eq!(
            serde_json::to_vec(f).unwrap(),
            serde_json::to_vec(&out.faces[&id]).unwrap()
        );
        assert_eq!(
            source.game_attributes.uv1.get(&id),
            out.game_attributes.uv1.get(&id)
        );
        assert_eq!(
            source.game_attributes.colors.get(&id),
            out.game_attributes.colors.get(&id)
        );
    }
    for (&id, p) in &source.vertices {
        if vertices.contains(&id) || !source.faces.values().any(|f| f.vertices.contains(&id)) {
            assert_eq!(p.map(f32::to_bits), out.vertices[&id].map(f32::to_bits));
        }
    }
    for (&id, e) in &source.edges {
        if e.vertices.iter().all(|v| vertices.contains(v)) {
            assert_eq!(
                serde_json::to_vec(e).unwrap(),
                serde_json::to_vec(&out.edges[&id]).unwrap()
            );
        }
    }
    assert!(
        out.vertices
            .keys()
            .chain(source.vertices.keys())
            .all(|v| v.0 < out.next_id)
    );
}
#[test]
fn selected_trim_preserves_unrelated_holed_ngons_fields_and_endpoint_order() {
    let mut m = source();
    let ids = selected(&m);
    assert_eq!(ids.len(), 32);
    assert_eq!(
        m.faces
            .values()
            .filter(|f| !f.hole_starts.is_empty())
            .count(),
        2
    );
    assert_eq!(triangulate(&m).unwrap().mesh.triangles.len(), 96);
    assert!((volume(&m) - 25.244140625).abs() < 1e-12);
    for (&id, f) in &m.faces {
        if !ids.contains(&id) {
            m.game_attributes.uv1.insert(
                id,
                f.vertices
                    .iter()
                    .map(|v| [m.vertices[v][0], m.vertices[v][1]])
                    .collect(),
            );
            m.game_attributes.colors.insert(
                id,
                (0..f.vertices.len())
                    .map(|i| [i as f32 / f.vertices.len() as f32, 0.25, 0.75, 1.])
                    .collect(),
            );
        }
    }
    for (&id, f) in &mut m.faces {
        if !ids.contains(&id) {
            f.corner_uvs[0][0] = -0.;
        }
    }
    for e in m.edges.values_mut() {
        e.vertices.reverse();
        e.seam = true;
        e.crease = -0.;
    }
    // Ordinary source validation rejects isolated vertices before cutting.
    let mut orphaned = m.clone();
    orphaned
        .vertices
        .insert(VertexId(orphaned.next_id), [100., -0., -2.]);
    orphaned.next_id += 1;
    let failure = plan_trim(&orphaned, params()).unwrap_err();
    assert!(failure.to_string().contains("isolated vertex"), "{failure}");
    validate(&m).unwrap();
    let planned = plan_trim(&m, params()).unwrap();
    let out = evaluate_reference(&planned).unwrap();
    validate(&out).unwrap();
    preserved(&m, &out);
    assert!((volume(&out) - 229163. / 16384.).abs() < 2e-6);
    let untouched = m
        .faces
        .keys()
        .filter(|id| !ids.contains(id))
        .copied()
        .collect::<Vec<_>>();
    assert_eq!(planned.output_roles["untouched"], untouched);
    let requested = m.edges.keys().copied().collect::<BTreeSet<_>>();
    let children =
        plane_trim::edge_descendants(&planned, &out, &ids, &params(), &requested).unwrap();
    for (&id, e) in &m.edges {
        if e.vertices.iter().all(|v| m.vertices[v][0] >= 3.) {
            assert_eq!(children[&id], vec![id]);
        }
    }
    let before = serde_json::to_vec(&m).unwrap();
    let report = plane_trim::inspect_section(&m, &ids, &params().plane).unwrap();
    assert_eq!(before, serde_json::to_vec(&m).unwrap());
    assert_eq!(
        (
            report.regions.len(),
            report.regions[0].outer.len(),
            report.regions[0].holes[0].len()
        ),
        (1, 8, 8)
    );
    assert!(
        report.regions[0]
            .source_faces
            .iter()
            .all(|id| ids.contains(id))
    );
}
fn move_gland(m: &mut PolyMesh, scale: f32, x: f32, z: f32) {
    for p in m.vertices.values_mut() {
        if p[0] >= 3. {
            *p = [p[0] * scale + x, p[1] * scale, p[2] * scale + z];
        }
    }
}
#[test]
fn protected_holed_cap_contact_crossing_tiny_gap_and_bore_controls() {
    let base = source();
    let mut p = params();
    p.plane = Plane {
        origin: [0., 0., 1.25],
        normal: [0., 0., 1.],
    };
    p.max_rounding_error = 0.;
    // A small closed gland inside the housing: its lower holed polygon touches
    // the intended cap. All of its original outer/hole triangles must be audited.
    for dz in [0., -2f32.powi(-23)] {
        let mut m = base.clone();
        move_gland(&mut m, 0.25, -2., 1.25 + dz);
        validate(&m).unwrap();
        let error = plan_trim(&m, p.clone())
            .err()
            .expect("unselected holed cap contact accepted");
        let msg = error.to_string();
        assert!(
            msg.contains("contact") || msg.contains("intersection"),
            "{msg}"
        );
    }
    let mut gap = base.clone();
    move_gland(&mut gap, 0.25, -2., 1.25 + 2f32.powi(-23));
    validate(&gap).unwrap();
    let out = evaluate_reference(&plan_trim(&gap, p.clone()).unwrap()).unwrap();
    preserved(&gap, &out);
    // Entire gland is inside the real through-port, including its lower holed cap
    // on the authored plane. The cap's filled region must not cover the bore.
    let mut bore = base.clone();
    move_gland(&mut bore, 0.0625, -0.25, 1.25);
    validate(&bore).unwrap();
    let out = evaluate_reference(&plan_trim(&bore, p).unwrap()).unwrap();
    preserved(&bore, &out);
}
#[test]
fn selected_ngons_and_incomplete_components_still_reject_atomically() {
    let m = source();
    let before = serde_json::to_vec(&m).unwrap();
    let ids = selected(&m);
    for target in [
        m.faces.keys().copied().collect(),
        ids[..ids.len() - 1].to_vec(),
    ] {
        assert!(
            plan(
                &m,
                &Operation::PlaneTrim {
                    faces: target.clone(),
                    params: Box::new(params())
                }
            )
            .is_err()
        );
        assert!(plane_trim::inspect_section(&m, &target, &params().plane).is_err());
    }
    let gland = m
        .faces
        .keys()
        .filter(|id| !ids.contains(id))
        .copied()
        .collect::<Vec<_>>();
    let error = plan(
        &m,
        &Operation::PlaneTrim {
            faces: gland.clone(),
            params: Box::new(params()),
        },
    )
    .err()
    .unwrap();
    assert!(error.to_string().contains("simple triangles or quads"));
    assert!(plane_trim::inspect_section(&m, &gland, &params().plane).is_err());
    assert_eq!(before, serde_json::to_vec(&m).unwrap());
}
#[test]
fn mixed_domain_keeps_intended_contact_and_global_relative_precision_guards() {
    let base = source();
    let contact = evaluate_reference(
        &plan(
            &base,
            &Operation::IndexedSurface {
                params: Box::new(indexed_surface::Params {
                    positions: vec![
                        [-1.25, -0.125, 0.828125],
                        [-0.75, -0.125, 0.953125],
                        [-1., 0.125, 0.859375],
                    ],
                    faces: vec![vec![0, 1, 2]],
                    face_groups: BTreeMap::new(),
                    vertex_groups: BTreeMap::new(),
                    coordinate_bound: 8.,
                    max_rounding_error: 0.,
                    material: 4,
                }),
            },
        )
        .unwrap(),
    )
    .unwrap();
    validate(&contact).unwrap();
    let error = plan_trim(&contact, params())
        .err()
        .expect("mixed-domain exact cap contact accepted");
    assert!(error.to_string().contains("exact cap contacts"), "{error}");
    let mut tiny = base.clone();
    move_gland(&mut tiny, 2f32.powi(-12), 3., 0.);
    validate(&tiny).unwrap();
    let mut p = params();
    p.max_rounding_error = 1.;
    let error = plan_trim(&tiny, p)
        .err()
        .expect("protected local feature ignored");
    assert!(error.to_string().contains("feature"), "{error}");
}
