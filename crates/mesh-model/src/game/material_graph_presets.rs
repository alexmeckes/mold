//! Reusable procedural [`MaterialGraph`] presets re-exported from [`super::material_graph`].

use super::{BlendMode, ColorStop, MatNode, MaterialGraph, MathOp, OutputPbrPins};
use std::collections::BTreeMap;

/// Rich grained leather with subtle woven backing texture and darkened AO creases.
pub fn stitched_leather_graph() -> MaterialGraph {
    let mut nodes = BTreeMap::new();
    nodes.insert(
        "grain".into(),
        MatNode::LeatherGrain {
            scale: 14.0,
            pore_depth: 0.45,
            seed: 19,
        },
    );
    nodes.insert(
        "weave".into(),
        MatNode::FabricWeave {
            scale: 24.0,
            thread_width: 0.72,
            contrast: 0.35,
        },
    );
    nodes.insert("blend_w".into(), MatNode::ConstantScalar { value: 0.2 });
    nodes.insert(
        "combined_h".into(),
        MatNode::Math {
            op: MathOp::Lerp,
            a: "grain".into(),
            b: "weave".into(),
            factor: Some("blend_w".into()),
        },
    );
    nodes.insert(
        "leather_albedo".into(),
        MatNode::ColorRamp {
            input: "combined_h".into(),
            stops: vec![
                ColorStop {
                    position: 0.0,
                    color: [0.16, 0.08, 0.04],
                },
                ColorStop {
                    position: 0.6,
                    color: [0.38, 0.20, 0.10],
                },
                ColorStop {
                    position: 1.0,
                    color: [0.52, 0.30, 0.16],
                },
            ],
        },
    );
    nodes.insert("metallic".into(), MatNode::ConstantScalar { value: 0.02 });
    nodes.insert(
        "roughness".into(),
        MatNode::Remap {
            input: "combined_h".into(),
            in_min: 0.0,
            in_max: 1.0,
            out_min: 0.72,
            out_max: 0.38,
            clamp: true,
        },
    );
    nodes.insert("ao".into(), MatNode::AoMask { power: 1.2 });

    MaterialGraph {
        nodes,
        output: OutputPbrPins {
            base_color: "leather_albedo".into(),
            metallic: "metallic".into(),
            roughness: "roughness".into(),
            height: Some("combined_h".into()),
            normal: None,
            ao: Some("ao".into()),
            emissive: None,
        },
    }
}

/// Stylized vertical-gradient character armor/tunic graph showcasing [`MatNode::GradientZ`]:
/// darker grounded boots transitioning upward into warmer highlighted chest & shoulders.
pub fn stylized_character_gradient_graph(
    bottom_rgb: [f32; 3],
    mid_rgb: [f32; 3],
    top_rgb: [f32; 3],
    metallic: f32,
) -> MaterialGraph {
    let mut nodes = BTreeMap::new();
    nodes.insert("grad_z".into(), MatNode::GradientZ);
    nodes.insert(
        "grad_color".into(),
        MatNode::ColorRamp {
            input: "grad_z".into(),
            stops: vec![
                ColorStop {
                    position: 0.0,
                    color: bottom_rgb,
                },
                ColorStop {
                    position: 0.55,
                    color: mid_rgb,
                },
                ColorStop {
                    position: 1.0,
                    color: top_rgb,
                },
            ],
        },
    );
    nodes.insert(
        "detail".into(),
        MatNode::Fbm3D {
            scale: 7.5,
            octaves: 3,
            lacunarity: 2.0,
            gain: 0.5,
            seed: 41,
        },
    );
    nodes.insert(
        "detail_tint".into(),
        MatNode::ColorRamp {
            input: "detail".into(),
            stops: vec![
                ColorStop {
                    position: 0.0,
                    color: [0.86, 0.86, 0.88],
                },
                ColorStop {
                    position: 1.0,
                    color: [1.0, 1.0, 1.0],
                },
            ],
        },
    );
    nodes.insert("blend_amt".into(), MatNode::ConstantScalar { value: 0.35 });
    nodes.insert(
        "albedo".into(),
        MatNode::BlendColor {
            mode: BlendMode::Multiply,
            a: "grad_color".into(),
            b: "detail_tint".into(),
            factor: "blend_amt".into(),
        },
    );
    nodes.insert(
        "metallic".into(),
        MatNode::ConstantScalar {
            value: metallic.clamp(0.0, 1.0),
        },
    );
    nodes.insert(
        "roughness".into(),
        MatNode::Remap {
            input: "grad_z".into(),
            in_min: 0.0,
            in_max: 1.0,
            out_min: 0.78,
            out_max: 0.42,
            clamp: true,
        },
    );
    nodes.insert("ao".into(), MatNode::AoMask { power: 1.1 });

    MaterialGraph {
        nodes,
        output: OutputPbrPins {
            base_color: "albedo".into(),
            metallic: "metallic".into(),
            roughness: "roughness".into(),
            height: Some("detail".into()),
            normal: None,
            ao: Some("ao".into()),
            emissive: None,
        },
    }
}
