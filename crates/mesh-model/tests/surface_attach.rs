use mesh_model::{surface_attach::*, *};
fn fixture() -> (PolyMesh, Vec<FaceId>, Vec<FaceId>) {
    let m = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [0.2; 3] }),
        )
        .unwrap(),
    )
    .unwrap();
    let source = m.faces.keys().copied().collect::<Vec<_>>();
    let m = evaluate_reference(
        &plan(
            &m,
            &Operation::LinearArray {
                faces: source.clone(),
                offset: [0., 0., -3.],
                count: 2,
            },
        )
        .unwrap(),
    )
    .unwrap();
    let target = m
        .faces
        .iter()
        .filter(|(id, f)| {
            !source.contains(id)
                && f.vertices
                    .iter()
                    .all(|v| (m.vertices[v][2] + 2.9).abs() < 1e-5)
        })
        .map(|(id, _)| *id)
        .collect();
    (m, source, target)
}
fn params() -> SurfaceAttachParams {
    SurfaceAttachParams {
        samples: vec![[0., 0., -2.]],
        projection: conform::Projection::Directional {
            direction: [0., 0., -1.],
        },
        max_distance: 2.,
        normal_offset: 0.01,
        anchor: [0., 0., -0.1],
        source_forward: [1., 0., 0.],
        source_up: [0., 0., 1.],
        target_forward: [1., 0., 0.],
        normal_policy: conform::NormalPolicy::HitTriangle,
        ambiguity: conform::AmbiguityPolicy::Canonical,
        keep_original: false,
    }
}
#[test]
fn seated_contacts_preserve_attrs_and_atomic_misses() {
    let (mut m, faces, target_faces) = fixture();
    for id in &faces {
        let f = m.faces.get_mut(id).unwrap();
        f.material = 9;
        f.corner_uvs.fill([0.4, 0.6]);
        f.shading = FaceShading::Smooth;
        m.game_attributes
            .uv1
            .insert(*id, vec![[0.2, 0.3]; f.vertices.len()]);
        m.game_attributes
            .colors
            .insert(*id, vec![[0.1, 0.2, 0.3, 1.]; f.vertices.len()]);
    }
    for e in m.edges.values_mut() {
        if e.vertices.iter().all(|v| m.vertices[v][2] > -1.) {
            e.crease = 0.75;
            e.seam = true;
        }
    }
    let original = m.clone();
    let p = params();
    let report = inspect_contacts(&m, &target_faces, &p).unwrap();
    let h = report.samples[0].as_ref().unwrap();
    assert!(target_faces.contains(&h.face));
    assert!((h.point[2] + 2.9).abs() < 1e-5);
    assert!(h.normal[2] > 0.99);
    let operation = |params| Operation::SurfaceAttach {
        faces: faces.clone(),
        target_faces: target_faces.clone(),
        params,
    };
    let plan = plan(&m, &operation(p.clone())).unwrap();
    let out = evaluate_reference(&plan).unwrap();
    let copies = &plan.output_roles["instance_1"];
    for id in copies {
        assert_eq!(out.faces[id].material, 9);
        assert!(out.faces[id].corner_uvs.iter().all(|uv| *uv == [0.4, 0.6]));
        assert_eq!(out.game_attributes.uv1[id][0], [0.2, 0.3]);
        assert_eq!(out.game_attributes.colors[id][0], [0.1, 0.2, 0.3, 1.]);
        assert_eq!(out.faces[id].shading, FaceShading::Smooth);
    }
    let copied_vertices = copies
        .iter()
        .flat_map(|id| out.faces[id].vertices.iter().copied())
        .collect::<std::collections::BTreeSet<_>>();
    assert!(
        out.edges
            .values()
            .filter(|e| e.vertices.iter().all(|v| copied_vertices.contains(v)))
            .all(|e| e.seam && e.crease == 0.75)
    );
    let low = copies
        .iter()
        .flat_map(|id| out.faces[id].vertices.iter())
        .map(|v| out.vertices[v][2])
        .fold(f32::INFINITY, f32::min);
    assert!((low - (-2.89)).abs() < 1e-5);
    let mut miss = p.clone();
    miss.samples.push([4., 0., -2.]);
    assert!(mesh_model::plan(&m, &operation(miss)).is_err());
    assert_eq!(m, original);
    let mut touch = p;
    touch.normal_offset = 0.;
    assert!(mesh_model::plan(&m, &operation(touch)).is_err());
}
#[test]
fn rejects_partial_source_and_parallel_frames() {
    let (m, faces, target_faces) = fixture();
    let mut p = params();
    p.target_forward = [0., 0., 1.];
    assert!(
        plan(
            &m,
            &Operation::SurfaceAttach {
                faces: faces.clone(),
                target_faces: target_faces.clone(),
                params: p
            }
        )
        .is_err()
    );
    assert!(
        plan(
            &m,
            &Operation::SurfaceAttach {
                faces: vec![faces[0]],
                target_faces,
                params: params()
            }
        )
        .is_err()
    );
}
#[test]
fn multiple_samples_follow_opposite_oriented_triangle_normals() {
    let (m, faces, _) = fixture();
    let target_faces = m
        .faces
        .keys()
        .filter(|f| !faces.contains(f))
        .copied()
        .collect::<Vec<_>>();
    let mut p = params();
    p.projection = conform::Projection::Nearest;
    p.samples = vec![[0., 0., -2.], [0., 0., -4.]];
    let report = inspect_contacts(&m, &target_faces, &p).unwrap();
    assert!(report.samples[0].as_ref().unwrap().normal[2] > 0.99);
    assert!(report.samples[1].as_ref().unwrap().normal[2] < -0.99);
    let p = plan(
        &m,
        &Operation::SurfaceAttach {
            faces,
            target_faces,
            params: p,
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(p.output_roles["copies"].len(), 12);
    assert!(p.output_roles.contains_key("instance_2"));
    validate(&out).unwrap();
}
