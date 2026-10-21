use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::{
    game::{Edit, GameOperation, Surface},
    *,
};
#[test]
fn game_surface_edit_and_attribute_recipes_match_reference() {
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let run = |m: &PolyMesh, op: GameOperation| {
        let p = plan(m, &Operation::Game(op)).unwrap();
        let reference = evaluate_reference(&p).unwrap();
        let output = gpu.evaluate(&ctx, &p).unwrap().finish(&ctx).unwrap();
        assert_eq!(output.mesh(), &reference);
        reference
    };
    for surface in [
        Surface::Grid {
            size: [2.; 2],
            divisions: [3; 2],
        },
        Surface::Ring {
            outer_radius: 2.,
            inner_radius: 1.,
            segments: 12,
        },
        Surface::Wedge { size: [2.; 3] },
        Surface::Icosphere {
            radius: 1.,
            subdivisions: 1,
        },
        Surface::Ribbon {
            points: vec![[0., 0., 0.], [1., 0., 0.], [2., 1., 0.]],
            width: 0.2,
            up: [0., 0., 1.],
        },
    ] {
        run(
            &PolyMesh::default(),
            GameOperation::Create {
                surface,
                origin: [0.; 3],
                material: 0,
            },
        );
    }
    let mut m = run(
        &PolyMesh::default(),
        GameOperation::Create {
            surface: Surface::Grid {
                size: [2.; 2],
                divisions: [2; 2],
            },
            origin: [0.; 3],
            material: 1,
        },
    );
    for edit in [
        Edit::Displace {
            amplitude: 0.1,
            frequency: 0.7,
            seed: 2,
            direction: [0., 0., 1.],
        },
        Edit::Flatten {
            origin: [0.; 3],
            normal: [0., 0., 1.],
            strength: 1.,
        },
        Edit::Solidify {
            thickness: 0.2,
            material: 2,
        },
        Edit::UnwrapPack {
            padding: 0.01,
            channel: 1,
        },
        Edit::SetColors {
            rgba: [0.2, 0.4, 0.6, 1.],
        },
    ] {
        let faces = m.faces.keys().copied().collect();
        m = run(&m, GameOperation::Edit { faces, edit });
    }
    assert_eq!(m.game_attributes.colors.len(), m.faces.len());
    assert_eq!(m.game_attributes.uv1.len(), m.faces.len());
}
