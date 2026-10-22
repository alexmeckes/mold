use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;

fn housing() -> PolyMesh {
    let profile = Profile {
        outer: ProfileShape::Rectangle {
            center: [0.; 2],
            size: [8., 6.],
        },
        holes: vec![ProfileHole {
            name: "opening".into(),
            shape: ProfileShape::Rectangle {
                center: [0.; 2],
                size: [4., 2.],
            },
        }],
    };
    let flat = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Profile { profile }),
        )
        .unwrap(),
    )
    .unwrap();
    evaluate_reference(
        &plan(
            &flat,
            &Operation::ExtrudeProfile {
                face: *flat.faces.keys().next().unwrap(),
                height: 3.,
            },
        )
        .unwrap(),
    )
    .unwrap()
}
#[test]
fn gpu_executes_complete_opening_rim_and_explicit_optional_charts() {
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let mut m = housing();
    for (&id, f) in &m.faces {
        m.game_attributes.uv1.insert(id, f.corner_uvs.clone());
        m.game_attributes.colors.insert(
            id,
            f.vertices
                .iter()
                .map(|v| {
                    let q = m.vertices[v];
                    [(q[0] + 4.) / 8., (q[1] + 3.) / 6., q[2] / 3., 1.]
                })
                .collect(),
        );
    }
    let face = *m
        .faces
        .iter()
        .find(|(_, f)| {
            !f.hole_names.is_empty() && f.vertices.iter().all(|v| m.vertices[v][2] == 3.)
        })
        .unwrap()
        .0;
    for (profile, segments) in [
        (opening_rim::Profile::Chamfer, 1),
        (opening_rim::Profile::Round, 4),
        (opening_rim::Profile::Round, 16),
    ] {
        let p = plan(
            &m,
            &Operation::OpeningRim {
                face,
                hole: "opening".into(),
                width: 0.25,
                segments,
                profile,
            },
        )
        .unwrap();
        let expected = evaluate_reference(&p).unwrap();
        let actual = gpu.evaluate(&ctx, &p).unwrap().finish(&ctx).unwrap();
        assert_eq!(actual.mesh(), &expected);
        validate(actual.mesh()).unwrap();
        assert_eq!(p.output_roles["rim_faces"].len(), segments as usize * 4);
    }
    // Arbitrarily oriented cap and bore, translated away from the origin.
    for q in m.vertices.values_mut() {
        let [x, y, z] = q.map(f64::from);
        let a = 0.6 * y - 0.8 * z;
        *q = [
            (0.6 * x - 0.8 * a + 7.) as f32,
            (0.8 * x + 0.6 * a - 4.) as f32,
            (0.8 * y + 0.6 * z + 11.) as f32,
        ];
    }
    let p = plan(
        &m,
        &Operation::OpeningRim {
            face,
            hole: "opening".into(),
            width: 0.25,
            segments: 4,
            profile: opening_rim::Profile::Round,
        },
    )
    .unwrap();
    let expected = evaluate_reference(&p).unwrap();
    let actual = gpu.evaluate(&ctx, &p).unwrap().finish(&ctx).unwrap();
    assert_eq!(actual.mesh(), &expected);
    validate(actual.mesh()).unwrap();
}
