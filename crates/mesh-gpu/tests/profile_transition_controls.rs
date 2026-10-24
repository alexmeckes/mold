//! Actual adapter parity for transition construction and crease-preserving motion.
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::{
    quad_profile_network::{Cap, Params, RefinedParams},
    *,
};
fn fixture() -> (PolyMesh, Vec<FaceId>, Vec<EdgeId>) {
    let mut text = String::new();
    for y in [-4.875, -3.875, -2.625, -1.625, -1.] {
        for x in [-1.5, -0.75, 0., 0.75, 1.5] {
            text.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for j in 0..4 {
        for i in 0..4 {
            let a = j * 5 + i + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 6, a + 5));
        }
    }
    let mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    let ids: Vec<_> = [[0., -2.625, 0.], [0., -1.625, 0.]]
        .iter()
        .map(|q| *mesh.vertices.iter().find(|(_, p)| *p == q).unwrap().0)
        .collect();
    let edge = *mesh
        .edges
        .iter()
        .find(|(_, e)| ids.iter().all(|v| e.vertices.contains(v)))
        .unwrap()
        .0;
    let faces = mesh.faces.keys().copied().collect();
    (mesh, faces, vec![edge])
}
fn params() -> RefinedParams {
    RefinedParams {
        profile: Params {
            width: 0.3125,
            floor_width: 0.25,
            depth: 0.25,
            support: vec![],
            max_displacement: 0.3,
            stations: vec![],
            cap: Cap::Taper { length: 0.25 },
        },
        floor_collar: 0.0625,
        shoulder_collar: 0.03125,
        cap_pole: Some(0.5),
    }
}
fn source() -> PolyMesh {
    let mut text = String::new();
    for y in 0..9 {
        for x in 0..9 {
            let z = 0.;
            text.push_str(&format!("v {x} {y} {z}\n"));
        }
    }
    for y in 0..8 {
        for x in 0..8 {
            let a = y * 9 + x + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 10, a + 9));
        }
    }
    let mut mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for p in mesh.vertices.values_mut() {
        if p[0] == 2. && p[1] == 4. {
            p[2] = 0.4;
        }
    }
    for f in mesh.faces.values_mut() {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    }
    mesh
}
fn fair_params() -> subdivision_crease_fair::Params {
    subdivision_crease_fair::Params {
        strength: 0.9,
        iterations: 256,
        tolerance: 0.00001,
        max_displacement: 0.5,
    }
}

#[test]
fn actual_gpu_transition_controls_preserve_geometry_and_fields() {
    let ctx = GpuContext::new().unwrap();
    eprintln!(
        "transition controls actual adapter: {:?}",
        ctx.adapter_info()
    );
    let executor = GpuModelExecutor::new(&ctx).unwrap();
    let (profile, faces, edges) = fixture();
    let profile_op = Operation::QuadProfileNetworkRefined {
        faces,
        edges,
        params: params(),
    };
    let mut cage = source();
    for edge in cage.edges.values_mut() {
        if edge.vertices.iter().all(|v| cage.vertices[v][0] == 4.) {
            edge.crease = 0.5;
        }
    }
    let fair_op = Operation::SubdivisionCreaseFair {
        faces: cage.faces.keys().copied().collect(),
        pins: vec![],
        params: fair_params(),
    };
    for (mesh, op) in [(&profile, &profile_op), (&cage, &fair_op)] {
        let original = mesh.clone();
        let recipe = plan(mesh, op).unwrap();
        let reference = evaluate_reference(&recipe).unwrap();
        let gpu = executor
            .evaluate(&ctx, &recipe)
            .unwrap()
            .finish(&ctx)
            .unwrap();
        assert_eq!(gpu.mesh(), &reference);
        validate(gpu.mesh()).unwrap();
        assert_eq!(mesh, &original);
        if matches!(op, Operation::SubdivisionCreaseFair { .. }) {
            assert_eq!(gpu.mesh().faces, mesh.faces);
            assert_eq!(gpu.mesh().edges, mesh.edges);
            assert_eq!(gpu.mesh().game_attributes, mesh.game_attributes);
            for v in &recipe.vertex_roles["protected"] {
                assert_eq!(gpu.mesh().vertices[v], mesh.vertices[v]);
            }
        }
    }
    let mut bad = params();
    bad.floor_collar = bad.profile.floor_width;
    let (_, faces, edges) = fixture();
    assert!(
        plan(
            &profile,
            &Operation::QuadProfileNetworkRefined {
                faces,
                edges,
                params: bad
            }
        )
        .is_err()
    );
    assert!(
        plan(
            &cage,
            &Operation::SubdivisionCreaseFair {
                faces: cage.faces.keys().copied().collect(),
                pins: cage.vertices.keys().copied().collect(),
                params: fair_params()
            }
        )
        .is_err()
    );
}
