//! Bitwise checks for ordinary f32 recipe operation boundaries, not tolerances.
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;
fn source() -> PolyMesh {
    // Original failing earth/turf slope coordinates before staging translations.
    let bits = [
        [0x40f66666, 0xc091999a, 0xbf266666],
        [0x40d40000, 0xc0bc0000, 0xbd23d70a],
        [0xc0d40000, 0x40bc0000, 0xbd23d70a],
        [0x40f8cccd, 0xc0926666, 0x00000000],
        [0xc0f8cccd, 0x40926666, 0x00000000],
        [0x00000000, 0x00000000, 0x3f800000],
    ];
    let text = bits
        .iter()
        .map(|p| {
            format!(
                "v {} {} {}\n",
                f32::from_bits(p[0]),
                f32::from_bits(p[1]),
                f32::from_bits(p[2])
            )
        })
        .collect::<String>()
        + "f 1 2 3\nf 4 5 6\n";
    let mesh = obj::import_obj(&text, &Default::default(), 1).unwrap().mesh;
    assert_eq!(
        mesh.vertices
            .values()
            .map(|p| p.map(f32::to_bits))
            .collect::<Vec<_>>(),
        bits
    );
    mesh
}
fn vertex_bits(mesh: &PolyMesh) -> Vec<(VertexId, [u32; 3])> {
    mesh.vertices
        .iter()
        .map(|(id, p)| (*id, p.map(f32::to_bits)))
        .collect()
}
#[test]
fn ordinary_recipe_rounding_matches_reference_bits() {
    let ctx = GpuContext::new().unwrap();
    println!("actual GPU adapter: {:?}", ctx.adapter_info());
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let mesh = source();
    let slope = plan(
        &mesh,
        &Operation::Transform {
            vertices: mesh.vertices.keys().copied().collect(),
            matrix: [
                [1., 0., 0.],
                [0., 1., 0.],
                [f32::from_bits(0x3da3d70a), f32::from_bits(0x3d23d70a), 1.],
            ],
            offset: [0.; 3],
        },
    )
    .unwrap();
    let mut weighted = slope.clone();
    for recipe in &mut weighted.positions {
        let source = recipe.terms[0].source;
        recipe.terms = vec![
            PositionTerm { source, weight: 1. },
            PositionTerm {
                source,
                weight: -f32::from_bits(0x3f800001),
            },
        ];
        recipe.matrix = [[1e6, 0., 0.], [0., 1e6, 0.], [0., 0., 1e6]];
    }
    let mut differences = Vec::new();
    for (label, recipe) in [
        ("original_slope", slope),
        ("weighted_cancellation", weighted),
    ] {
        let expected = evaluate_reference(&recipe).unwrap();
        let actual = gpu.execute(&ctx, &recipe).unwrap();
        if vertex_bits(&actual) != vertex_bits(&expected) {
            differences.push(format!(
                "{label}: GPU {:?}; CPU {:?}",
                vertex_bits(&actual),
                vertex_bits(&expected)
            ));
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}
