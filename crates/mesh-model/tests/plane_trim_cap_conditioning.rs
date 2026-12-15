use mesh_model::{
    plane_trim::{KeepSide, Params, Plane},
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
        keep: KeepSide::Positive,
        cap: true,
        material: 79,
        max_rounding_error: 1e-6,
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
#[test]
fn ordinary_positive_flat_cap_uses_conditioned_connectivity_with_all_policy_checks() {
    let m = source();
    let before = serde_json::to_vec(&m).unwrap();
    let ids = selected(&m);
    let planned = plan(
        &m,
        &Operation::PlaneTrim {
            faces: ids.clone(),
            params: Box::new(params()),
        },
    )
    .unwrap();
    let out = evaluate_reference(&planned).unwrap();
    validate(&out).unwrap();
    assert_eq!(before, serde_json::to_vec(&m).unwrap());
    assert!(planned.literal_positions);
    assert!((volume(&out) - 265397. / 16384.).abs() < 2e-6);
    assert_eq!(
        planned.output_roles["positive"],
        planned.output_roles["faces"]
    );
    assert!(planned.output_roles["negative"].is_empty());
    assert_eq!(planned.output_roles["untouched"].len(), 10);
    for (&id, f) in &m.faces {
        if !ids.contains(&id) {
            assert_eq!(
                serde_json::to_vec(f).unwrap(),
                serde_json::to_vec(&out.faces[&id]).unwrap()
            );
            for v in &f.vertices {
                assert_eq!(
                    m.vertices[v].map(f32::to_bits),
                    out.vertices[v].map(f32::to_bits)
                );
            }
        }
    }
    let caps = planned.output_roles["caps"]
        .iter()
        .copied()
        .collect::<BTreeSet<_>>();
    for id in caps {
        let f = &out.faces[&id];
        assert_eq!(f.corner_uvs, vec![[0., 0.], [1., 0.], [0., 1.]]);
        assert_eq!(out.game_attributes.uv1[&id], f.corner_uvs);
        assert_eq!(
            out.game_attributes.colors[&id],
            vec![[0.25, 0.625, 0.75, 1.]; 3]
        );
        let [a, b, c] = <[VertexId; 3]>::try_from(f.vertices.as_slice())
            .unwrap()
            .map(|v| out.vertices[&v].map(f64::from));
        let u = std::array::from_fn::<_, 3, _>(|k| b[k] - a[k]);
        let v = std::array::from_fn::<_, 3, _>(|k| c[k] - a[k]);
        let n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        assert!(-0.25 * n[0] + 0.125 * n[1] + n[2] < 0.);
    }
}
#[test]
fn conditioned_cap_keeps_authored_zero_error_and_real_contact_rejections_atomic() {
    let base = source();
    let before = serde_json::to_vec(&base).unwrap();
    let mut p = params();
    p.max_rounding_error = 0.;
    let error = plan(
        &base,
        &Operation::PlaneTrim {
            faces: selected(&base),
            params: Box::new(p),
        },
    )
    .err()
    .expect("zero error budget accepted");
    assert!(error.to_string().contains("binary32 conversion"));
    assert_eq!(before, serde_json::to_vec(&base).unwrap());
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
    let before = serde_json::to_vec(&contact).unwrap();
    let error = plan(
        &contact,
        &Operation::PlaneTrim {
            faces: selected(&contact),
            params: Box::new(params()),
        },
    )
    .err()
    .expect("intended contact accepted");
    assert!(
        error.to_string().contains("contact") || error.to_string().contains("intersection"),
        "{error}"
    );
    assert_eq!(before, serde_json::to_vec(&contact).unwrap());
}
