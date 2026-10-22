use mesh_model::*;
use std::collections::BTreeMap;
fn apply(m: &PolyMesh, op: Operation) -> PolyMesh {
    evaluate_reference(&plan(m, &op).unwrap()).unwrap()
}
fn fixture() -> PolyMesh {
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
fn actual_gpu_matches_segmented_bore_and_asymmetric_second_mouth() {
    let ctx = mesh_gpu::GpuContext::new().unwrap();
    eprintln!("actual adapter: {:?}", ctx.adapter_info());
    let gpu = mesh_gpu::modeling::GpuModelExecutor::new(&ctx).unwrap();
    let mut m = fixture();
    for (z, width) in [(0., 1.), (3., 0.4)] {
        let p = plan(&m, &op(cap(&m, z), width)).unwrap();
        let expected = evaluate_reference(&p).unwrap();
        let actual = gpu.evaluate(&ctx, &p).unwrap().finish(&ctx).unwrap();
        assert_eq!(actual.mesh(), &expected);
        closed(actual.mesh());
        m = actual.mesh().clone();
    }
}
