//! Unit tests for `MatNode::GradientZ` vertical character-shading node.

use super::*;
use crate::game::uv::{SmartUvOptions, smart_unwrap_and_pack};
use crate::{Operation, Primitive, plan_and_evaluate};

#[test]
fn gradient_z_node_is_monotonic_bounded_and_roundtrips_json() {
    // 1. JSON serialization & deserialization roundtrip (`{"kind":"gradient_z"}`).
    let node = MatNode::GradientZ;
    let json = serde_json::to_string(&node).expect("serialize GradientZ");
    assert_eq!(json, r#"{"kind":"gradient_z"}"#);
    let parsed: MatNode = serde_json::from_str(&json).expect("deserialize GradientZ");
    assert_eq!(parsed, MatNode::GradientZ);

    // 2. Build a tall vertical box (z in [0.0, 2.0]) with explicit planar UV mapping so
    //    texel row y directly tracks vertical Z height: bottom (z=0) -> v=0, top (z=2) -> v=1.
    let (_, mut tall_box) = plan_and_evaluate(
        &PolyMesh::default(),
        &Operation::Primitive(Primitive::Box {
            size: [0.6, 0.6, 2.0],
        }),
    )
    .expect("box");
    // Shift z from [-1, 1] -> [0, 2] and assign clean smart UVs.
    for p in tall_box.vertices.values_mut() {
        p[2] += 1.0;
    }
    let all_faces: Vec<_> = tall_box.faces.keys().copied().collect();
    let _ = smart_unwrap_and_pack(&mut tall_box, &all_faces, &SmartUvOptions::default())
        .expect("unwrap");

    // Graph feeding `GradientZ` straight into a grayscale `ColorRamp` so albedo luminance == z_norm.
    let mut nodes = BTreeMap::new();
    nodes.insert("gz".into(), MatNode::GradientZ);
    nodes.insert(
        "albedo".into(),
        MatNode::ColorRamp {
            input: "gz".into(),
            stops: vec![
                ColorStop {
                    position: 0.0,
                    color: [0.0, 0.0, 0.0],
                },
                ColorStop {
                    position: 1.0,
                    color: [1.0, 1.0, 1.0],
                },
            ],
        },
    );
    nodes.insert("met".into(), MatNode::ConstantScalar { value: 0.0 });
    nodes.insert("rgh".into(), MatNode::ConstantScalar { value: 0.6 });
    let graph = MaterialGraph {
        nodes,
        output: OutputPbrPins {
            base_color: "albedo".into(),
            metallic: "met".into(),
            roughness: "rgh".into(),
            height: Some("gz".into()),
            normal: None,
            ao: None,
            emissive: None,
        },
    };

    // Full MaterialGraph JSON roundtrip + static DAG type-checking.
    let graph_json = serde_json::to_string(&graph).expect("serialize graph");
    let decoded_graph: MaterialGraph =
        serde_json::from_str(&graph_json).expect("deserialize graph");
    assert_eq!(decoded_graph, graph);
    decoded_graph.validate().expect("GradientZ graph validates");

    let maps = evaluate_material_graph(
        &tall_box,
        &decoded_graph,
        &MaterialGraphOptions {
            resolution: 64,
            ao_samples: 4,
            dilation_px: 2,
            ..MaterialGraphOptions::default()
        },
    )
    .expect("evaluate GradientZ graph");

    assert!(maps.rasterized_texels > 100);
    // Sample baked albedo luminance across all rasterized pixels: verify both low (boots ~ 0.0)
    // and high (shoulders/crown ~ 1.0) values appear and stay strictly within [0, 255].
    let mut min_lum = 255u8;
    let mut max_lum = 0u8;
    for px in maps.albedo_rgb.as_chunks::<3>().0 {
        min_lum = min_lum.min(px[0]);
        max_lum = max_lum.max(px[0]);
        assert!((px[0] as i16 - px[1] as i16).abs() <= 1);
        assert!((px[0] as i16 - px[2] as i16).abs() <= 1);
    }
    assert!(
        min_lum <= 12 && max_lum >= 243,
        "GradientZ must span [0.0, 1.0] vertically across mesh bounds, got [{min_lum}, {max_lum}]"
    );

    // Direct monotonicity check via CompiledGraph::eval_node_at at z_norm = 0.0, 0.25, 0.5, 0.75, 1.0.
    let compiled = CompiledGraph::compile(&decoded_graph).expect("compile");
    let mut prev = -1.0_f64;
    for step in 0..=8 {
        let zn = (step as f64) / 8.0;
        let ctx = SampleCtx {
            pos: [0.0, 0.0, zn * 2.0],
            normal: [0.0, 1.0, 0.0],
            uv: [0.5, 0.5],
            curvature: 0.5,
            ao: 1.0,
            z_norm: zn,
        };
        let mut cache = vec![EvalVal::Scalar(0.0); compiled.nodes.len()];
        for i in 0..compiled.nodes.len() {
            cache[i] = compiled.eval_node_at(i, ctx, &mut cache);
        }
        let h_val = cache[compiled.height.unwrap()].as_scalar();
        assert!(
            (h_val - zn).abs() < 1e-12,
            "GradientZ expected {zn}, got {h_val}"
        );
        assert!(h_val > prev, "GradientZ must be strictly monotonic");
        prev = h_val;
    }
}
