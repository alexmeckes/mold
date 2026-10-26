use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;

#[test]
fn actual_gpu_shell_inset_extrude_and_mixed_region_continuations_match_reference() {
    let context = GpuContext::new().unwrap();
    eprintln!("actual GPU adapter: {:?}", context.adapter_info());
    let gpu = GpuModelExecutor::new(&context).unwrap();
    let mut source = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Plane { size: [4., 4.] }),
        )
        .unwrap(),
    )
    .unwrap();
    let face = *source.faces.keys().next().unwrap();
    source.faces.get_mut(&face).unwrap().quad_diagonal = Some(QuadDiagonal::OneThree);
    source
        .game_attributes
        .uv1
        .insert(face, vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]]);
    source
        .game_attributes
        .colors
        .insert(face, vec![[0.25, 0.5, 0.75, 1.]; 4]);
    let shell = plan(
        &source,
        &Operation::QuadShell {
            faces: vec![face],
            params: quad_shell::QuadShellParams {
                thickness: 0.25,
                placement: variable_shell::ShellPlacement::Inward,
                weights: vec![],
            },
        },
    )
    .unwrap();
    let mut snapshot = gpu
        .evaluate(&context, &shell)
        .unwrap()
        .finish(&context)
        .unwrap();
    assert_eq!(snapshot.mesh(), &evaluate_reference(&shell).unwrap());
    let cap = shell.output_roles["front"][0];
    for operation in [
        Operation::Inset {
            face: cap,
            distance: 0.5,
        },
        Operation::Extrude {
            faces: vec![cap],
            offset: [0., 0., 0.5],
        },
        Operation::Inset {
            face: cap,
            distance: 0.25,
        },
    ] {
        let p = plan(snapshot.mesh(), &operation).unwrap();
        snapshot = gpu
            .evaluate_from_snapshot(&context, &snapshot, &p)
            .unwrap()
            .finish(&context)
            .unwrap();
        assert_eq!(snapshot.mesh(), &evaluate_reference(&p).unwrap());
    }

    let mut mixed = obj::import_obj(
        "v 0 0 0\nv 1 0 0\nv 2 0 0\nv 0 1 0\nv 1 1 0\nv 2 1 0\nf 1 2 5\nf 1 5 4\nf 2 3 6 5\n",
        &obj::ImportOptions::default(),
        1,
    )
    .unwrap()
    .mesh;
    for (&id, face) in &mixed.faces {
        mixed
            .game_attributes
            .uv1
            .insert(id, face.corner_uvs.clone());
        mixed
            .game_attributes
            .colors
            .insert(id, vec![[0.25, 0.5, 0.75, 1.]; face.vertices.len()]);
    }
    let faces = mixed.faces.keys().copied().collect::<Vec<_>>();
    for operation in [
        Operation::ExtrudeNormalRegion {
            faces: faces.clone(),
            params: extrude_normal_region::Params {
                distance: 0.25,
                taper: 1.,
                segments: 2,
            },
        },
        Operation::ExtrudeCurvedRegion {
            faces: faces.clone(),
            params: curved_region_extrude::Params {
                direction: [0., 0., 1.],
                offset: [0., 0., 0.25],
                scale: [1., 1.],
                twist_degrees: 0.,
                segments: 2,
                pivot: [0., 0., 0.],
                tangent: [1., 0., 0.],
            },
        },
    ] {
        let p = plan(&mixed, &operation).unwrap();
        let snapshot = gpu
            .evaluate(&context, &p)
            .unwrap()
            .finish(&context)
            .unwrap();
        assert_eq!(snapshot.mesh(), &evaluate_reference(&p).unwrap());
        let next = plan(
            snapshot.mesh(),
            &Operation::ExtrudeNormalRegion {
                faces: p.output_roles["cap"].clone(),
                params: extrude_normal_region::Params {
                    distance: 0.125,
                    taper: 1.,
                    segments: 1,
                },
            },
        )
        .unwrap();
        let edited = gpu
            .evaluate_from_snapshot(&context, &snapshot, &next)
            .unwrap()
            .finish(&context)
            .unwrap();
        assert_eq!(edited.mesh(), &evaluate_reference(&next).unwrap());
    }
}
