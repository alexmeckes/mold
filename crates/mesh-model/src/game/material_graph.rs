//! Composable, serializable procedural PBR material node graph (DAG).
//!
//! Pure safe Rust (`#![forbid(unsafe_code)]`), deterministic `BTreeMap`/`BTreeSet`
//! evaluation, cycle & type validation, parallel native / sequential `wasm32`
//! execution, UV gutter dilation, and raw + PNG outputs ready for glTF 2.0 or
//! BC1/BC4/BC5 KTX2 compression.

use super::bake::{
    MAX_BAKE_SIZE, build_mesh_bvh_for_graph, compute_vertex_curvatures_for_graph,
    cosine_hemisphere_for_graph, dilate_rgb_map, encode_rgb_png_pub, tangents_for_graph,
};
use crate::{ModelError, PolyMesh, cross, dot, invalid, validate};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Output pin value type for static DAG type-checking.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PinType {
    Scalar,
    Color,
    Vec3,
}

/// Distance mode for [`MatNode::Voronoi3D`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VoronoiMode {
    F1,
    F2MinusF1,
    CellId,
}

/// Scalar arithmetic operator for [`MatNode::Math`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MathOp {
    Add,
    Sub,
    Mul,
    Lerp,
    Min,
    Max,
    Pow,
}

/// Color compositing mode for [`MatNode::BlendColor`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BlendMode {
    Mix,
    Multiply,
    Overlay,
    Screen,
}

/// Single control stop in a [`MatNode::ColorRamp`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ColorStop {
    pub position: f32,
    pub color: [f32; 3],
}

/// Procedural node in a [`MaterialGraph`] DAG.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum MatNode {
    ConstantScalar {
        value: f32,
    },
    ConstantColor {
        rgb: [f32; 3],
    },
    WorldPosition,
    WorldNormal,
    UvCoord,
    #[serde(alias = "noise_3d")]
    Noise3D {
        scale: f32,
        #[serde(default)]
        seed: u32,
    },
    #[serde(alias = "fbm_3d")]
    Fbm3D {
        scale: f32,
        #[serde(default = "default_octaves")]
        octaves: u32,
        #[serde(default = "default_lacunarity")]
        lacunarity: f32,
        #[serde(default = "default_gain")]
        gain: f32,
        #[serde(default)]
        seed: u32,
    },
    #[serde(alias = "voronoi_3d")]
    Voronoi3D {
        scale: f32,
        #[serde(default = "default_jitter")]
        jitter: f32,
        #[serde(default = "default_voronoi_mode")]
        mode: VoronoiMode,
        #[serde(default)]
        seed: u32,
    },
    Triplanar {
        source: String,
        #[serde(default = "default_one")]
        scale: f32,
        #[serde(default = "default_sharpness")]
        sharpness: f32,
    },
    CurvatureMask {
        #[serde(default = "default_curv_gain")]
        gain: f32,
        #[serde(default)]
        bias: f32,
    },
    AoMask {
        #[serde(default = "default_one")]
        power: f32,
    },
    HeightSlopeMask {
        height_min: f32,
        height_max: f32,
        slope_min: f32,
        slope_max: f32,
    },
    EdgeWear {
        #[serde(default = "default_curv_gain")]
        curvature_gain: f32,
        #[serde(default = "default_noise_scale")]
        noise_scale: f32,
        #[serde(default = "default_half")]
        noise_strength: f32,
        #[serde(default = "default_half")]
        threshold: f32,
        #[serde(default)]
        seed: u32,
    },
    FabricWeave {
        scale: f32,
        #[serde(default = "default_thread_width")]
        thread_width: f32,
        #[serde(default = "default_half")]
        contrast: f32,
    },
    LeatherGrain {
        scale: f32,
        #[serde(default = "default_half")]
        pore_depth: f32,
        #[serde(default)]
        seed: u32,
    },
    StoneFracture {
        scale: f32,
        #[serde(default = "default_crack_width")]
        crack_width: f32,
        #[serde(default = "default_one")]
        depth: f32,
        #[serde(default)]
        seed: u32,
    },
    WoodRings {
        scale: f32,
        #[serde(default = "default_ring_freq")]
        ring_frequency: f32,
        #[serde(default = "default_half")]
        turbulence: f32,
        #[serde(default)]
        seed: u32,
    },
    Math {
        op: MathOp,
        a: String,
        b: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        factor: Option<String>,
    },
    Remap {
        input: String,
        in_min: f32,
        in_max: f32,
        out_min: f32,
        out_max: f32,
        #[serde(default = "default_true")]
        clamp: bool,
    },
    ColorRamp {
        input: String,
        stops: Vec<ColorStop>,
    },
    BlendColor {
        mode: BlendMode,
        a: String,
        b: String,
        factor: String,
    },
    NormalFromHeight {
        height: String,
        #[serde(default = "default_one")]
        strength: f32,
    },
}

fn default_octaves() -> u32 {
    4
}
fn default_lacunarity() -> f32 {
    2.0
}
fn default_gain() -> f32 {
    0.5
}
fn default_jitter() -> f32 {
    0.85
}
fn default_voronoi_mode() -> VoronoiMode {
    VoronoiMode::F1
}
fn default_one() -> f32 {
    1.0
}
fn default_half() -> f32 {
    0.5
}
fn default_sharpness() -> f32 {
    4.0
}
fn default_curv_gain() -> f32 {
    2.0
}
fn default_noise_scale() -> f32 {
    6.0
}
fn default_thread_width() -> f32 {
    0.75
}
fn default_crack_width() -> f32 {
    0.08
}
fn default_ring_freq() -> f32 {
    8.0
}
fn default_true() -> bool {
    true
}

/// Terminal PBR output bindings of a [`MaterialGraph`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OutputPbrPins {
    pub base_color: String,
    pub metallic: String,
    pub roughness: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normal: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ao: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emissive: Option<String>,
}

/// Serializable, deterministic procedural PBR material DAG.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MaterialGraph {
    pub nodes: BTreeMap<String, MatNode>,
    pub output: OutputPbrPins,
}

/// Execution options for [`evaluate_material_graph`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct MaterialGraphOptions {
    /// Square output texture resolution in pixels (`64..=4096`, default `256`).
    pub resolution: u32,
    /// Number of deterministic hemisphere rays per texel when `AoMask` is present (`4..=64`, default `12`).
    pub ao_samples: u32,
    /// Optional explicit AO ray radius; `None` defaults to `0.35 * bbox_diag`.
    pub ao_radius: Option<f32>,
    /// Number of 8-neighbor UV gutter dilation passes (`0..=16`, default `4`).
    pub dilation_px: u32,
    /// Default normal strength when deriving tangent normals from `output.height` (default `1.5`).
    pub height_normal_strength: f32,
}

impl Default for MaterialGraphOptions {
    fn default() -> Self {
        Self {
            resolution: 256,
            ao_samples: 12,
            ao_radius: None,
            dilation_px: 4,
            height_normal_strength: 1.5,
        }
    }
}

/// Output PNGs and raw byte buffers produced by [`evaluate_material_graph`].
#[derive(Clone, Debug, PartialEq)]
pub struct MaterialGraphMaps {
    pub resolution: u32,
    pub albedo_png: Vec<u8>,
    pub metallic_roughness_png: Vec<u8>,
    pub normal_png: Vec<u8>,
    pub ao_png: Vec<u8>,
    pub emissive_png: Option<Vec<u8>>,
    pub albedo_rgb: Vec<u8>,
    pub metallic_roughness_rgb: Vec<u8>,
    pub normal_rgb: Vec<u8>,
    pub ao_gray: Vec<u8>,
    pub emissive_rgb: Option<Vec<u8>>,
    pub coverage: f32,
    pub rasterized_texels: usize,
}

impl MatNode {
    /// Returns the static output [`PinType`] of this node (resolving `Triplanar` from its source).
    fn output_type(&self, resolved: &BTreeMap<String, PinType>) -> Result<PinType, ModelError> {
        Ok(match self {
            Self::ConstantScalar { .. }
            | Self::Noise3D { .. }
            | Self::Fbm3D { .. }
            | Self::Voronoi3D { .. }
            | Self::CurvatureMask { .. }
            | Self::AoMask { .. }
            | Self::HeightSlopeMask { .. }
            | Self::EdgeWear { .. }
            | Self::FabricWeave { .. }
            | Self::LeatherGrain { .. }
            | Self::StoneFracture { .. }
            | Self::WoodRings { .. }
            | Self::Math { .. }
            | Self::Remap { .. } => PinType::Scalar,
            Self::ConstantColor { .. } | Self::ColorRamp { .. } | Self::BlendColor { .. } => {
                PinType::Color
            }
            Self::WorldPosition
            | Self::WorldNormal
            | Self::UvCoord
            | Self::NormalFromHeight { .. } => PinType::Vec3,
            Self::Triplanar { source, .. } => *resolved
                .get(source)
                .ok_or_else(|| invalid(format!("triplanar references unknown node '{source}'")))?,
        })
    }

    fn dependencies(&self) -> Vec<&str> {
        match self {
            Self::Triplanar { source, .. } => vec![source.as_str()],
            Self::Math { a, b, factor, .. } => {
                let mut deps = vec![a.as_str(), b.as_str()];
                if let Some(f) = factor {
                    deps.push(f.as_str());
                }
                deps
            }
            Self::Remap { input, .. } | Self::ColorRamp { input, .. } => vec![input.as_str()],
            Self::BlendColor { a, b, factor, .. } => vec![a.as_str(), b.as_str(), factor.as_str()],
            Self::NormalFromHeight { height, .. } => vec![height.as_str()],
            _ => Vec::new(),
        }
    }

    fn validate_params(&self, name: &str) -> Result<(), ModelError> {
        match self {
            Self::ConstantScalar { value } => {
                if !value.is_finite() {
                    return Err(invalid(format!("node '{name}' value must be finite")));
                }
            }
            Self::ConstantColor { rgb } => {
                if rgb.iter().any(|c| !c.is_finite()) {
                    return Err(invalid(format!("node '{name}' rgb must be finite")));
                }
            }
            Self::Noise3D { scale, .. }
            | Self::LeatherGrain { scale, .. }
            | Self::FabricWeave { scale, .. }
            | Self::StoneFracture { scale, .. }
            | Self::WoodRings { scale, .. } => {
                if !scale.is_finite() || *scale <= 0.0 {
                    return Err(invalid(format!("node '{name}' scale must be finite > 0")));
                }
            }
            Self::Fbm3D {
                scale,
                octaves,
                lacunarity,
                gain,
                ..
            } => {
                if !scale.is_finite()
                    || *scale <= 0.0
                    || !(1..=8).contains(octaves)
                    || !lacunarity.is_finite()
                    || *lacunarity <= 0.0
                    || !gain.is_finite()
                    || *gain <= 0.0
                {
                    return Err(invalid(format!("node '{name}' invalid Fbm3D parameters")));
                }
            }
            Self::Voronoi3D { scale, jitter, .. } => {
                if !scale.is_finite()
                    || *scale <= 0.0
                    || !jitter.is_finite()
                    || !(0.0..=1.0).contains(jitter)
                {
                    return Err(invalid(format!(
                        "node '{name}' invalid Voronoi3D parameters"
                    )));
                }
            }
            Self::Triplanar {
                scale, sharpness, ..
            } => {
                if !scale.is_finite()
                    || *scale <= 0.0
                    || !sharpness.is_finite()
                    || *sharpness <= 0.0
                {
                    return Err(invalid(format!(
                        "node '{name}' invalid Triplanar parameters"
                    )));
                }
            }
            Self::Remap {
                in_min,
                in_max,
                out_min,
                out_max,
                ..
            } => {
                if [in_min, in_max, out_min, out_max]
                    .iter()
                    .any(|v| !v.is_finite())
                    || (in_max - in_min).abs() <= 1e-12
                {
                    return Err(invalid(format!("node '{name}' invalid Remap range")));
                }
            }
            Self::ColorRamp { stops, .. } => {
                if stops.is_empty() {
                    return Err(invalid(format!(
                        "node '{name}' ColorRamp requires >= 1 stop"
                    )));
                }
                for stop in stops {
                    if !stop.position.is_finite() || stop.color.iter().any(|c| !c.is_finite()) {
                        return Err(invalid(format!(
                            "node '{name}' ColorRamp stop values must be finite"
                        )));
                    }
                }
            }
            Self::NormalFromHeight { strength, .. } if !strength.is_finite() || *strength < 0.0 => {
                return Err(invalid(format!(
                    "node '{name}' NormalFromHeight strength must be finite >= 0"
                )));
            }
            _ => {}
        }
        Ok(())
    }
}

impl MaterialGraph {
    /// Validates every node reference, rejects cycles via Kahn's topological sort, and
    /// checks static input/output pin types. Returns deterministic topological node order.
    pub fn validate(&self) -> Result<Vec<String>, ModelError> {
        if self.nodes.is_empty() {
            return Err(invalid("MaterialGraph must contain at least one node"));
        }

        let mut indegree: BTreeMap<&str, usize> = BTreeMap::new();
        let mut dependents: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (name, node) in &self.nodes {
            if name.trim().is_empty() {
                return Err(invalid("MaterialGraph node names must be non-empty"));
            }
            node.validate_params(name)?;
            indegree.entry(name.as_str()).or_insert(0);
            for dep in node.dependencies() {
                if !self.nodes.contains_key(dep) {
                    return Err(invalid(format!(
                        "node '{name}' references missing dependency '{dep}'"
                    )));
                }
                if dep == name.as_str() {
                    return Err(invalid(format!(
                        "cycle detected in MaterialGraph at node '{name}'"
                    )));
                }
                *indegree.entry(name.as_str()).or_insert(0) += 1;
                dependents.entry(dep).or_default().push(name.as_str());
            }
        }

        // Deterministic Kahn's topological sort using BTreeSet.
        let mut ready: BTreeSet<&str> = indegree
            .iter()
            .filter_map(|(&k, &deg)| (deg == 0).then_some(k))
            .collect();
        let mut order: Vec<String> = Vec::with_capacity(self.nodes.len());
        while let Some(cur) = ready.pop_first() {
            order.push(cur.to_owned());
            if let Some(children) = dependents.get(cur) {
                for &child in children {
                    let deg = indegree.get_mut(child).unwrap();
                    *deg -= 1;
                    if *deg == 0 {
                        ready.insert(child);
                    }
                }
            }
        }
        if order.len() != self.nodes.len() {
            return Err(invalid(
                "cycle detected in MaterialGraph: graph must be a DAG",
            ));
        }

        // Static pin type checking in topological order.
        let mut types: BTreeMap<String, PinType> = BTreeMap::new();
        for name in &order {
            let node = &self.nodes[name];
            match node {
                MatNode::Math { op, a, b, factor } => {
                    if types[a] != PinType::Scalar || types[b] != PinType::Scalar {
                        return Err(invalid(format!(
                            "Math node '{name}' requires Scalar inputs"
                        )));
                    }
                    if *op == MathOp::Lerp {
                        let Some(f) = factor else {
                            return Err(invalid(format!(
                                "Math(Lerp) node '{name}' requires 'factor' pin"
                            )));
                        };
                        if types[f] != PinType::Scalar {
                            return Err(invalid(format!(
                                "Math(Lerp) node '{name}' factor must be Scalar"
                            )));
                        }
                    }
                }
                MatNode::Remap { input, .. } | MatNode::ColorRamp { input, .. } => {
                    if types[input] != PinType::Scalar {
                        return Err(invalid(format!("node '{name}' requires Scalar input")));
                    }
                }
                MatNode::BlendColor { a, b, factor, .. } => {
                    if types[a] != PinType::Color
                        || types[b] != PinType::Color
                        || types[factor] != PinType::Scalar
                    {
                        return Err(invalid(format!(
                            "BlendColor node '{name}' requires (Color, Color, Scalar) inputs"
                        )));
                    }
                }
                MatNode::NormalFromHeight { height, .. } if types[height] != PinType::Scalar => {
                    return Err(invalid(format!(
                        "NormalFromHeight node '{name}' requires Scalar height input"
                    )));
                }
                _ => {}
            }
            let out_ty = node.output_type(&types)?;
            types.insert(name.clone(), out_ty);
        }

        // Validate terminal OutputPbrPins exist and have matching types.
        let check_pin = |pin_name: &str,
                         expected: PinType,
                         label: &str|
         -> Result<(), ModelError> {
            let actual = types.get(pin_name).ok_or_else(|| {
                invalid(format!(
                    "output.{label} references missing node '{pin_name}'"
                ))
            })?;
            if *actual != expected {
                return Err(invalid(format!(
                    "output.{label} expects {expected:?} but node '{pin_name}' produces {actual:?}"
                )));
            }
            Ok(())
        };
        check_pin(&self.output.base_color, PinType::Color, "base_color")?;
        check_pin(&self.output.metallic, PinType::Scalar, "metallic")?;
        check_pin(&self.output.roughness, PinType::Scalar, "roughness")?;
        if let Some(h) = &self.output.height {
            check_pin(h, PinType::Scalar, "height")?;
        }
        if let Some(n) = &self.output.normal {
            check_pin(n, PinType::Vec3, "normal")?;
        }
        if let Some(a) = &self.output.ao {
            check_pin(a, PinType::Scalar, "ao")?;
        }
        if let Some(e) = &self.output.emissive {
            check_pin(e, PinType::Color, "emissive")?;
        }

        Ok(order)
    }

    fn uses_ao_mask(&self) -> bool {
        self.nodes
            .values()
            .any(|n| matches!(n, MatNode::AoMask { .. }))
    }
}

// ============================================================================
// Deterministic 3D Procedural Noise & Pattern Primitives
// ============================================================================

#[inline]
fn hash3(x: i32, y: i32, z: i32, seed: u32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x27D4_EB2D)
        ^ (y as u32).wrapping_mul(0x1656_67B1)
        ^ (z as u32).wrapping_mul(0x9E37_79B9)
        ^ seed.wrapping_mul(0x85EB_CA6B);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^ (h >> 15)
}

#[inline]
fn hash3_f64(x: i32, y: i32, z: i32, seed: u32) -> f64 {
    f64::from(hash3(x, y, z, seed)) / f64::from(u32::MAX)
}

#[inline]
fn fade(t: f64) -> f64 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

#[inline]
fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

fn value_noise_3d(p: [f64; 3], seed: u32) -> f64 {
    let ix = p[0].floor() as i32;
    let iy = p[1].floor() as i32;
    let iz = p[2].floor() as i32;
    let fx = fade(p[0] - f64::from(ix));
    let fy = fade(p[1] - f64::from(iy));
    let fz = fade(p[2] - f64::from(iz));

    let c000 = hash3_f64(ix, iy, iz, seed);
    let c100 = hash3_f64(ix + 1, iy, iz, seed);
    let c010 = hash3_f64(ix, iy + 1, iz, seed);
    let c110 = hash3_f64(ix + 1, iy + 1, iz, seed);
    let c001 = hash3_f64(ix, iy, iz + 1, seed);
    let c101 = hash3_f64(ix + 1, iy, iz + 1, seed);
    let c011 = hash3_f64(ix, iy + 1, iz + 1, seed);
    let c111 = hash3_f64(ix + 1, iy + 1, iz + 1, seed);

    let x00 = lerp(c000, c100, fx);
    let x10 = lerp(c010, c110, fx);
    let x01 = lerp(c001, c101, fx);
    let x11 = lerp(c011, c111, fx);
    let y0 = lerp(x00, x10, fy);
    let y1 = lerp(x01, x11, fy);
    lerp(y0, y1, fz)
}

fn fbm_3d(p: [f64; 3], octaves: u32, lacunarity: f64, gain: f64, seed: u32) -> f64 {
    let mut amp = 1.0_f64;
    let mut freq = 1.0_f64;
    let mut sum = 0.0_f64;
    let mut norm = 0.0_f64;
    for oct in 0..octaves {
        let q = [p[0] * freq, p[1] * freq, p[2] * freq];
        sum += amp * value_noise_3d(q, seed.wrapping_add(oct.wrapping_mul(1013)));
        norm += amp;
        freq *= lacunarity;
        amp *= gain;
    }
    if norm > 0.0 { sum / norm } else { 0.5 }
}

fn voronoi_3d(p: [f64; 3], jitter: f64, seed: u32) -> (f64, f64, f64) {
    let ix = p[0].floor() as i32;
    let iy = p[1].floor() as i32;
    let iz = p[2].floor() as i32;
    let mut f1 = f64::INFINITY;
    let mut f2 = f64::INFINITY;
    let mut best_cell = 0.0_f64;

    for dz in -1..=1 {
        for dy in -1..=1 {
            for dx in -1..=1 {
                let cx = ix + dx;
                let cy = iy + dy;
                let cz = iz + dz;
                let jx = 0.5 + (hash3_f64(cx, cy, cz, seed) - 0.5) * jitter;
                let jy = 0.5 + (hash3_f64(cx, cy, cz, seed.wrapping_add(17)) - 0.5) * jitter;
                let jz = 0.5 + (hash3_f64(cx, cy, cz, seed.wrapping_add(31)) - 0.5) * jitter;
                let vx = f64::from(cx) + jx - p[0];
                let vy = f64::from(cy) + jy - p[1];
                let vz = f64::from(cz) + jz - p[2];
                let d2 = vx * vx + vy * vy + vz * vz;
                if d2 < f1 {
                    f2 = f1;
                    f1 = d2;
                    best_cell = hash3_f64(cx, cy, cz, seed.wrapping_add(73));
                } else if d2 < f2 {
                    f2 = d2;
                }
            }
        }
    }
    (f1.sqrt(), f2.sqrt(), best_cell)
}

#[derive(Clone, Copy)]
enum EvalVal {
    Scalar(f64),
    Vec3([f64; 3]),
}

impl EvalVal {
    #[inline]
    fn as_scalar(self) -> f64 {
        match self {
            Self::Scalar(s) => s,
            Self::Vec3(v) => v[0],
        }
    }
    #[inline]
    fn as_vec3(self) -> [f64; 3] {
        match self {
            Self::Scalar(s) => [s, s, s],
            Self::Vec3(v) => v,
        }
    }
}

#[derive(Clone, Copy)]
struct SampleCtx {
    pos: [f64; 3],
    normal: [f64; 3],
    uv: [f64; 2],
    curvature: f64,
    ao: f64,
    z_norm: f64,
}

/// Compiled indexed DAG representation for fast zero-allocation per-texel evaluation.
enum CompiledNode {
    ConstantScalar(f64),
    ConstantColor([f64; 3]),
    WorldPosition,
    WorldNormal,
    UvCoord,
    Noise3D {
        scale: f64,
        seed: u32,
    },
    Fbm3D {
        scale: f64,
        octaves: u32,
        lacunarity: f64,
        gain: f64,
        seed: u32,
    },
    Voronoi3D {
        scale: f64,
        jitter: f64,
        mode: VoronoiMode,
        seed: u32,
    },
    Triplanar {
        source: usize,
        scale: f64,
        sharpness: f64,
    },
    CurvatureMask {
        gain: f64,
        bias: f64,
    },
    AoMask {
        power: f64,
    },
    HeightSlopeMask {
        height_min: f64,
        height_max: f64,
        slope_min: f64,
        slope_max: f64,
    },
    EdgeWear {
        curvature_gain: f64,
        noise_scale: f64,
        noise_strength: f64,
        threshold: f64,
        seed: u32,
    },
    FabricWeave {
        scale: f64,
        thread_width: f64,
        contrast: f64,
    },
    LeatherGrain {
        scale: f64,
        pore_depth: f64,
        seed: u32,
    },
    StoneFracture {
        scale: f64,
        crack_width: f64,
        depth: f64,
        seed: u32,
    },
    WoodRings {
        scale: f64,
        ring_frequency: f64,
        turbulence: f64,
        seed: u32,
    },
    Math {
        op: MathOp,
        a: usize,
        b: usize,
        factor: Option<usize>,
    },
    Remap {
        input: usize,
        in_min: f64,
        in_max: f64,
        out_min: f64,
        out_max: f64,
        clamp: bool,
    },
    ColorRamp {
        input: usize,
        stops: Vec<(f64, [f64; 3])>,
    },
    BlendColor {
        mode: BlendMode,
        a: usize,
        b: usize,
        factor: usize,
    },
    NormalFromHeight {
        height: usize,
        strength: f64,
    },
}

struct CompiledGraph {
    nodes: Vec<CompiledNode>,
    base_color: usize,
    metallic: usize,
    roughness: usize,
    height: Option<usize>,
    normal: Option<usize>,
    ao: Option<usize>,
    emissive: Option<usize>,
}

impl CompiledGraph {
    fn compile(graph: &MaterialGraph) -> Result<Self, ModelError> {
        let order = graph.validate()?;
        let mut idx_map: BTreeMap<&str, usize> = BTreeMap::new();
        for (i, name) in order.iter().enumerate() {
            idx_map.insert(name.as_str(), i);
        }
        let mut nodes = Vec::with_capacity(order.len());
        for name in &order {
            let compiled = match &graph.nodes[name] {
                MatNode::ConstantScalar { value } => {
                    CompiledNode::ConstantScalar(f64::from(*value))
                }
                MatNode::ConstantColor { rgb } => CompiledNode::ConstantColor(rgb.map(f64::from)),
                MatNode::WorldPosition => CompiledNode::WorldPosition,
                MatNode::WorldNormal => CompiledNode::WorldNormal,
                MatNode::UvCoord => CompiledNode::UvCoord,
                MatNode::Noise3D { scale, seed } => CompiledNode::Noise3D {
                    scale: f64::from(*scale),
                    seed: *seed,
                },
                MatNode::Fbm3D {
                    scale,
                    octaves,
                    lacunarity,
                    gain,
                    seed,
                } => CompiledNode::Fbm3D {
                    scale: f64::from(*scale),
                    octaves: *octaves,
                    lacunarity: f64::from(*lacunarity),
                    gain: f64::from(*gain),
                    seed: *seed,
                },
                MatNode::Voronoi3D {
                    scale,
                    jitter,
                    mode,
                    seed,
                } => CompiledNode::Voronoi3D {
                    scale: f64::from(*scale),
                    jitter: f64::from(*jitter),
                    mode: *mode,
                    seed: *seed,
                },
                MatNode::Triplanar {
                    source,
                    scale,
                    sharpness,
                } => CompiledNode::Triplanar {
                    source: idx_map[source.as_str()],
                    scale: f64::from(*scale),
                    sharpness: f64::from(*sharpness),
                },
                MatNode::CurvatureMask { gain, bias } => CompiledNode::CurvatureMask {
                    gain: f64::from(*gain),
                    bias: f64::from(*bias),
                },
                MatNode::AoMask { power } => CompiledNode::AoMask {
                    power: f64::from(*power),
                },
                MatNode::HeightSlopeMask {
                    height_min,
                    height_max,
                    slope_min,
                    slope_max,
                } => CompiledNode::HeightSlopeMask {
                    height_min: f64::from(*height_min),
                    height_max: f64::from(*height_max),
                    slope_min: f64::from(*slope_min),
                    slope_max: f64::from(*slope_max),
                },
                MatNode::EdgeWear {
                    curvature_gain,
                    noise_scale,
                    noise_strength,
                    threshold,
                    seed,
                } => CompiledNode::EdgeWear {
                    curvature_gain: f64::from(*curvature_gain),
                    noise_scale: f64::from(*noise_scale),
                    noise_strength: f64::from(*noise_strength),
                    threshold: f64::from(*threshold),
                    seed: *seed,
                },
                MatNode::FabricWeave {
                    scale,
                    thread_width,
                    contrast,
                } => CompiledNode::FabricWeave {
                    scale: f64::from(*scale),
                    thread_width: f64::from(*thread_width),
                    contrast: f64::from(*contrast),
                },
                MatNode::LeatherGrain {
                    scale,
                    pore_depth,
                    seed,
                } => CompiledNode::LeatherGrain {
                    scale: f64::from(*scale),
                    pore_depth: f64::from(*pore_depth),
                    seed: *seed,
                },
                MatNode::StoneFracture {
                    scale,
                    crack_width,
                    depth,
                    seed,
                } => CompiledNode::StoneFracture {
                    scale: f64::from(*scale),
                    crack_width: f64::from(*crack_width),
                    depth: f64::from(*depth),
                    seed: *seed,
                },
                MatNode::WoodRings {
                    scale,
                    ring_frequency,
                    turbulence,
                    seed,
                } => CompiledNode::WoodRings {
                    scale: f64::from(*scale),
                    ring_frequency: f64::from(*ring_frequency),
                    turbulence: f64::from(*turbulence),
                    seed: *seed,
                },
                MatNode::Math { op, a, b, factor } => CompiledNode::Math {
                    op: *op,
                    a: idx_map[a.as_str()],
                    b: idx_map[b.as_str()],
                    factor: factor.as_ref().map(|f| idx_map[f.as_str()]),
                },
                MatNode::Remap {
                    input,
                    in_min,
                    in_max,
                    out_min,
                    out_max,
                    clamp,
                } => CompiledNode::Remap {
                    input: idx_map[input.as_str()],
                    in_min: f64::from(*in_min),
                    in_max: f64::from(*in_max),
                    out_min: f64::from(*out_min),
                    out_max: f64::from(*out_max),
                    clamp: *clamp,
                },
                MatNode::ColorRamp { input, stops } => {
                    let mut sorted: Vec<(f64, [f64; 3])> = stops
                        .iter()
                        .map(|s| (f64::from(s.position), s.color.map(f64::from)))
                        .collect();
                    sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
                    CompiledNode::ColorRamp {
                        input: idx_map[input.as_str()],
                        stops: sorted,
                    }
                }
                MatNode::BlendColor { mode, a, b, factor } => CompiledNode::BlendColor {
                    mode: *mode,
                    a: idx_map[a.as_str()],
                    b: idx_map[b.as_str()],
                    factor: idx_map[factor.as_str()],
                },
                MatNode::NormalFromHeight { height, strength } => CompiledNode::NormalFromHeight {
                    height: idx_map[height.as_str()],
                    strength: f64::from(*strength),
                },
            };
            nodes.push(compiled);
        }

        Ok(Self {
            nodes,
            base_color: idx_map[graph.output.base_color.as_str()],
            metallic: idx_map[graph.output.metallic.as_str()],
            roughness: idx_map[graph.output.roughness.as_str()],
            height: graph.output.height.as_ref().map(|s| idx_map[s.as_str()]),
            normal: graph.output.normal.as_ref().map(|s| idx_map[s.as_str()]),
            ao: graph.output.ao.as_ref().map(|s| idx_map[s.as_str()]),
            emissive: graph.output.emissive.as_ref().map(|s| idx_map[s.as_str()]),
        })
    }

    fn eval_node_at(&self, idx: usize, ctx: SampleCtx, cache: &mut [EvalVal]) -> EvalVal {
        match &self.nodes[idx] {
            CompiledNode::ConstantScalar(v) => EvalVal::Scalar(*v),
            CompiledNode::ConstantColor(rgb) => EvalVal::Vec3(*rgb),
            CompiledNode::WorldPosition => EvalVal::Vec3(ctx.pos),
            CompiledNode::WorldNormal => EvalVal::Vec3(ctx.normal),
            CompiledNode::UvCoord => EvalVal::Vec3([ctx.uv[0], ctx.uv[1], 0.0]),
            CompiledNode::Noise3D { scale, seed } => {
                let p = [ctx.pos[0] * scale, ctx.pos[1] * scale, ctx.pos[2] * scale];
                EvalVal::Scalar(value_noise_3d(p, *seed))
            }
            CompiledNode::Fbm3D {
                scale,
                octaves,
                lacunarity,
                gain,
                seed,
            } => {
                let p = [ctx.pos[0] * scale, ctx.pos[1] * scale, ctx.pos[2] * scale];
                EvalVal::Scalar(fbm_3d(p, *octaves, *lacunarity, *gain, *seed))
            }
            CompiledNode::Voronoi3D {
                scale,
                jitter,
                mode,
                seed,
            } => {
                let p = [ctx.pos[0] * scale, ctx.pos[1] * scale, ctx.pos[2] * scale];
                let (f1, f2, cell) = voronoi_3d(p, *jitter, *seed);
                let val = match mode {
                    VoronoiMode::F1 => f1.clamp(0.0, 1.0),
                    VoronoiMode::F2MinusF1 => (f2 - f1).clamp(0.0, 1.0),
                    VoronoiMode::CellId => cell,
                };
                EvalVal::Scalar(val)
            }
            CompiledNode::Triplanar {
                source,
                scale,
                sharpness,
            } => {
                let wx = ctx.normal[0].abs().powf(*sharpness);
                let wy = ctx.normal[1].abs().powf(*sharpness);
                let wz = ctx.normal[2].abs().powf(*sharpness);
                let wsum = (wx + wy + wz).max(1e-9);
                let bx = wx / wsum;
                let by = wy / wsum;
                let bz = wz / wsum;
                let mut cx = ctx;
                cx.pos = [ctx.pos[1] * scale, ctx.pos[2] * scale, 0.0];
                cx.uv = [ctx.pos[1] * scale, ctx.pos[2] * scale];
                let mut cy = ctx;
                cy.pos = [ctx.pos[0] * scale, ctx.pos[2] * scale, 0.0];
                cy.uv = [ctx.pos[0] * scale, ctx.pos[2] * scale];
                let mut cz = ctx;
                cz.pos = [ctx.pos[0] * scale, ctx.pos[1] * scale, 0.0];
                cz.uv = [ctx.pos[0] * scale, ctx.pos[1] * scale];

                let mut tmp = vec![EvalVal::Scalar(0.0); *source + 1];
                let vx = self.eval_prefix(*source, cx, &mut tmp);
                let vy = self.eval_prefix(*source, cy, &mut tmp);
                let vz = self.eval_prefix(*source, cz, &mut tmp);
                match (vx, vy, vz) {
                    (EvalVal::Scalar(a), EvalVal::Scalar(b), EvalVal::Scalar(c)) => {
                        EvalVal::Scalar(a * bx + b * by + c * bz)
                    }
                    _ => {
                        let a = vx.as_vec3();
                        let b = vy.as_vec3();
                        let c = vz.as_vec3();
                        EvalVal::Vec3([
                            a[0] * bx + b[0] * by + c[0] * bz,
                            a[1] * bx + b[1] * by + c[1] * bz,
                            a[2] * bx + b[2] * by + c[2] * bz,
                        ])
                    }
                }
            }
            CompiledNode::CurvatureMask { gain, bias } => {
                EvalVal::Scalar(((ctx.curvature - 0.5) * gain + 0.5 + bias).clamp(0.0, 1.0))
            }
            CompiledNode::AoMask { power } => EvalVal::Scalar(ctx.ao.clamp(0.0, 1.0).powf(*power)),
            CompiledNode::HeightSlopeMask {
                height_min,
                height_max,
                slope_min,
                slope_max,
            } => {
                let h_span = (height_max - height_min).max(1e-6);
                let s_span = (slope_max - slope_min).max(1e-6);
                let h = ((ctx.z_norm - height_min) / h_span).clamp(0.0, 1.0);
                let s = ((ctx.normal[2] - slope_min) / s_span).clamp(0.0, 1.0);
                EvalVal::Scalar(h * s)
            }
            CompiledNode::EdgeWear {
                curvature_gain,
                noise_scale,
                noise_strength,
                threshold,
                seed,
            } => {
                let convex = ((ctx.curvature - 0.5) * 2.0 * curvature_gain).max(0.0);
                let n = fbm_3d(
                    [
                        ctx.pos[0] * noise_scale,
                        ctx.pos[1] * noise_scale,
                        ctx.pos[2] * noise_scale,
                    ],
                    3,
                    2.0,
                    0.5,
                    *seed,
                );
                let raw = convex + (n - 0.5) * noise_strength;
                EvalVal::Scalar(((raw - threshold) * 4.0).clamp(0.0, 1.0))
            }
            CompiledNode::FabricWeave {
                scale,
                thread_width,
                contrast,
            } => {
                let u = ctx.uv[0] * scale;
                let v = ctx.uv[1] * scale;
                let iu = u.floor() as i64;
                let iv = v.floor() as i64;
                let fu = u - u.floor();
                let fv = v - v.floor();
                let half_w = 0.5 * thread_width.clamp(0.1, 0.99);
                let warp = (1.0 - ((fu - 0.5).abs() / half_w).min(1.0)).powf(0.6);
                let weft = (1.0 - ((fv - 0.5).abs() / half_w).min(1.0)).powf(0.6);
                let over_warp = ((iu + iv) & 1) == 0;
                let h = if over_warp {
                    warp.max(weft * 0.45)
                } else {
                    weft.max(warp * 0.45)
                };
                EvalVal::Scalar((0.5 + (h - 0.5) * (1.0 + contrast)).clamp(0.0, 1.0))
            }
            CompiledNode::LeatherGrain {
                scale,
                pore_depth,
                seed,
            } => {
                let p = [ctx.pos[0] * scale, ctx.pos[1] * scale, ctx.pos[2] * scale];
                let (f1, f2, _) = voronoi_3d(p, 0.9, *seed);
                let crease = ((f2 - f1) * 4.0).clamp(0.0, 1.0);
                let dome = (1.0 - f1 * 0.8).clamp(0.0, 1.0);
                let fine =
                    value_noise_3d([p[0] * 3.0, p[1] * 3.0, p[2] * 3.0], seed.wrapping_add(5));
                let val =
                    lerp(1.0 - pore_depth, 1.0, crease) * (0.7 + 0.3 * dome) + (fine - 0.5) * 0.08;
                EvalVal::Scalar(val.clamp(0.0, 1.0))
            }
            CompiledNode::StoneFracture {
                scale,
                crack_width,
                depth,
                seed,
            } => {
                let warp = fbm_3d(
                    [ctx.pos[0] * scale, ctx.pos[1] * scale, ctx.pos[2] * scale],
                    3,
                    2.0,
                    0.5,
                    *seed,
                );
                let p = [
                    (ctx.pos[0] + warp * 0.15) * scale,
                    (ctx.pos[1] + warp * 0.15) * scale,
                    (ctx.pos[2] + warp * 0.15) * scale,
                ];
                let (_, f2_f1_hi, _) = {
                    let (f1, f2, c) = voronoi_3d(p, 0.9, seed.wrapping_add(11));
                    (f1, (f2 - f1).max(0.0), c)
                };
                let crack = (f2_f1_hi / crack_width.max(1e-4)).clamp(0.0, 1.0);
                let grain = fbm_3d(
                    [p[0] * 2.5, p[1] * 2.5, p[2] * 2.5],
                    4,
                    2.0,
                    0.5,
                    seed.wrapping_add(29),
                );
                let height = lerp(1.0 - depth.clamp(0.0, 1.0), 0.65 + 0.35 * grain, crack);
                EvalVal::Scalar(height.clamp(0.0, 1.0))
            }
            CompiledNode::WoodRings {
                scale,
                ring_frequency,
                turbulence,
                seed,
            } => {
                let p = [ctx.pos[0] * scale, ctx.pos[1] * scale, ctx.pos[2] * scale];
                let n = fbm_3d([p[0] * 0.5, p[1] * 0.5, p[2] * 0.15], 3, 2.0, 0.5, *seed);
                let r = (p[0] * p[0] + p[1] * p[1]).sqrt() + turbulence * n;
                let ring = 0.5 + 0.5 * (r * ring_frequency * std::f64::consts::TAU).sin();
                EvalVal::Scalar(ring.clamp(0.0, 1.0))
            }
            CompiledNode::Math { op, a, b, factor } => {
                let va = cache[*a].as_scalar();
                let vb = cache[*b].as_scalar();
                let res = match op {
                    MathOp::Add => va + vb,
                    MathOp::Sub => va - vb,
                    MathOp::Mul => va * vb,
                    MathOp::Lerp => {
                        let t = factor.map_or(0.5, |f| cache[f].as_scalar());
                        lerp(va, vb, t)
                    }
                    MathOp::Min => va.min(vb),
                    MathOp::Max => va.max(vb),
                    MathOp::Pow => va.max(0.0).powf(vb),
                };
                EvalVal::Scalar(if res.is_finite() { res } else { 0.0 })
            }
            CompiledNode::Remap {
                input,
                in_min,
                in_max,
                out_min,
                out_max,
                clamp,
            } => {
                let v = cache[*input].as_scalar();
                let mut t = (v - in_min) / (in_max - in_min);
                if *clamp {
                    t = t.clamp(0.0, 1.0);
                }
                EvalVal::Scalar(lerp(*out_min, *out_max, t))
            }
            CompiledNode::ColorRamp { input, stops } => {
                let t = cache[*input].as_scalar();
                if t <= stops[0].0 {
                    EvalVal::Vec3(stops[0].1)
                } else if t >= stops.last().unwrap().0 {
                    EvalVal::Vec3(stops.last().unwrap().1)
                } else {
                    let mut col = stops[0].1;
                    for w in stops.windows(2) {
                        if t >= w[0].0 && t <= w[1].0 {
                            let span = (w[1].0 - w[0].0).max(1e-12);
                            let u = ((t - w[0].0) / span).clamp(0.0, 1.0);
                            col = [
                                lerp(w[0].1[0], w[1].1[0], u),
                                lerp(w[0].1[1], w[1].1[1], u),
                                lerp(w[0].1[2], w[1].1[2], u),
                            ];
                            break;
                        }
                    }
                    EvalVal::Vec3(col)
                }
            }
            CompiledNode::BlendColor { mode, a, b, factor } => {
                let ca = cache[*a].as_vec3();
                let cb = cache[*b].as_vec3();
                let t = cache[*factor].as_scalar().clamp(0.0, 1.0);
                let mut out = [0.0_f64; 3];
                for c in 0..3 {
                    let blended = match mode {
                        BlendMode::Mix => cb[c],
                        BlendMode::Multiply => ca[c] * cb[c],
                        BlendMode::Overlay => {
                            if ca[c] < 0.5 {
                                2.0 * ca[c] * cb[c]
                            } else {
                                1.0 - 2.0 * (1.0 - ca[c]) * (1.0 - cb[c])
                            }
                        }
                        BlendMode::Screen => 1.0 - (1.0 - ca[c]) * (1.0 - cb[c]),
                    };
                    out[c] = lerp(ca[c], blended, t).clamp(0.0, 1.0);
                }
                EvalVal::Vec3(out)
            }
            CompiledNode::NormalFromHeight { height, strength } => {
                // Finite-difference gradient in 3D tangent frame approximated from neighboring 3D offsets.
                let eps = 1e-3_f64;
                let h0 = cache[*height].as_scalar();
                let axis = if ctx.normal[0].abs() < 0.9 {
                    [1.0, 0.0, 0.0]
                } else {
                    [0.0, 1.0, 0.0]
                };
                let t_raw = cross(axis, ctx.normal);
                let t_len = dot(t_raw, t_raw).sqrt().max(1e-12);
                let tan = [t_raw[0] / t_len, t_raw[1] / t_len, t_raw[2] / t_len];
                let bitan = cross(ctx.normal, tan);

                let mut ctx_u = ctx;
                ctx_u.pos = [
                    ctx.pos[0] + tan[0] * eps,
                    ctx.pos[1] + tan[1] * eps,
                    ctx.pos[2] + tan[2] * eps,
                ];
                ctx_u.uv = [ctx.uv[0] + eps, ctx.uv[1]];
                let mut ctx_v = ctx;
                ctx_v.pos = [
                    ctx.pos[0] + bitan[0] * eps,
                    ctx.pos[1] + bitan[1] * eps,
                    ctx.pos[2] + bitan[2] * eps,
                ];
                ctx_v.uv = [ctx.uv[0], ctx.uv[1] + eps];

                let mut tmp = vec![EvalVal::Scalar(0.0); *height + 1];
                let hu = self.eval_prefix(*height, ctx_u, &mut tmp).as_scalar();
                let hv = self.eval_prefix(*height, ctx_v, &mut tmp).as_scalar();
                let dx = -(hu - h0) * (strength / eps) * 0.02;
                let dy = -(hv - h0) * (strength / eps) * 0.02;
                let len = (dx * dx + dy * dy + 1.0).sqrt();
                EvalVal::Vec3([dx / len, dy / len, 1.0 / len])
            }
        }
    }

    fn eval_prefix(&self, target: usize, ctx: SampleCtx, cache: &mut [EvalVal]) -> EvalVal {
        for i in 0..=target {
            cache[i] = self.eval_node_at(i, ctx, cache);
        }
        cache[target]
    }
}

#[inline]
fn f64_to_u8(v: f64) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// Evaluates `graph` across the UV0 space of `mesh`, producing deterministic PBR texture
/// maps (both raw byte buffers and encoded PNGs) with frontier UV gutter dilation.
pub fn evaluate_material_graph(
    mesh: &PolyMesh,
    graph: &MaterialGraph,
    options: &MaterialGraphOptions,
) -> Result<MaterialGraphMaps, ModelError> {
    if !(64..=MAX_BAKE_SIZE).contains(&options.resolution) {
        return Err(invalid(format!(
            "material graph resolution must be in 64..={MAX_BAKE_SIZE}"
        )));
    }
    if !(4..=64).contains(&options.ao_samples) {
        return Err(invalid("material graph ao_samples must be in 4..=64"));
    }
    if options.dilation_px > 16 {
        return Err(invalid("material graph dilation_px must be <= 16"));
    }
    if !options.height_normal_strength.is_finite() || options.height_normal_strength < 0.0 {
        return Err(invalid(
            "material graph height_normal_strength must be finite >= 0",
        ));
    }
    if mesh.faces.is_empty() || mesh.vertices.is_empty() {
        return Err(invalid("evaluate_material_graph requires a non-empty mesh"));
    }
    validate(mesh)?;

    let compiled = CompiledGraph::compile(graph)?;
    let (tri, corner_normals) = crate::shading::triangulate_with_corner_normals(mesh)?;
    let tri_count = tri.mesh.triangles.len();
    if tri_count == 0 {
        return Err(invalid("evaluate_material_graph mesh has zero triangles"));
    }

    let _tangents = tangents_for_graph(&tri, &corner_normals)?;
    let curvatures = compute_vertex_curvatures_for_graph(&tri);
    let need_ao = graph.uses_ao_mask() || compiled.ao.is_none();
    let bvh = need_ao.then(|| build_mesh_bvh_for_graph(&tri));
    let hemi_samples = cosine_hemisphere_for_graph(options.ao_samples);

    let mut z_min = f64::INFINITY;
    let mut z_max = f64::NEG_INFINITY;
    let mut bmin = [f64::INFINITY; 3];
    let mut bmax = [f64::NEG_INFINITY; 3];
    for p in &tri.mesh.positions {
        let z = f64::from(p[2]);
        z_min = z_min.min(z);
        z_max = z_max.max(z);
        for k in 0..3 {
            bmin[k] = bmin[k].min(f64::from(p[k]));
            bmax[k] = bmax[k].max(f64::from(p[k]));
        }
    }
    let diag =
        ((bmax[0] - bmin[0]).powi(2) + (bmax[1] - bmin[1]).powi(2) + (bmax[2] - bmin[2]).powi(2))
            .sqrt()
            .max(1e-4);
    let z_span = (z_max - z_min).max(1e-6);
    let ao_radius = options
        .ao_radius
        .map(f64::from)
        .unwrap_or(0.35 * diag)
        .max(1e-4);
    let ray_eps = (1e-4 * diag).max(1e-5);

    let res = options.resolution as usize;
    let total_px = res * res;

    // Rasterize UV0 triangles to per-texel (tri_idx, b0, b1, b2).
    let mut hits: Vec<(u32, f64, f64, f64)> = vec![(u32::MAX, 0.0, 0.0, 0.0); total_px];
    let res_f = res as f64;
    for ti in 0..tri_count {
        let uv = tri.mesh.corner_uvs[ti].map(|c| c.map(f64::from));
        let du1 = uv[1][0] - uv[0][0];
        let dv1 = uv[1][1] - uv[0][1];
        let du2 = uv[2][0] - uv[0][0];
        let dv2 = uv[2][1] - uv[0][1];
        let denom = du1 * dv2 - dv1 * du2;
        if !denom.is_finite() || denom.abs() <= 1e-14 {
            continue;
        }
        let inv_denom = 1.0 / denom;
        let u_min = uv[0][0].min(uv[1][0]).min(uv[2][0]);
        let u_max = uv[0][0].max(uv[1][0]).max(uv[2][0]);
        let v_min = uv[0][1].min(uv[1][1]).min(uv[2][1]);
        let v_max = uv[0][1].max(uv[1][1]).max(uv[2][1]);
        if u_max < 0.0 || u_min > 1.0 || v_max < 0.0 || v_min > 1.0 {
            continue;
        }
        let x0 = ((u_min * res_f).floor() as isize).clamp(0, res as isize - 1) as usize;
        let x1 = ((u_max * res_f).ceil() as isize).clamp(0, res as isize - 1) as usize;
        let y0 = (((1.0 - v_max) * res_f).floor() as isize).clamp(0, res as isize - 1) as usize;
        let y1 = (((1.0 - v_min) * res_f).ceil() as isize).clamp(0, res as isize - 1) as usize;

        for y in y0..=y1 {
            let v = 1.0 - (y as f64 + 0.5) / res_f;
            for x in x0..=x1 {
                let u = (x as f64 + 0.5) / res_f;
                let du = u - uv[0][0];
                let dv = v - uv[0][1];
                let b1 = (du * dv2 - dv * du2) * inv_denom;
                let b2 = (du1 * dv - dv1 * du) * inv_denom;
                let b0 = 1.0 - b1 - b2;
                if b0 >= -1e-4 && b1 >= -1e-4 && b2 >= -1e-4 {
                    let idx = y * res + x;
                    if hits[idx].0 == u32::MAX {
                        hits[idx] = (ti as u32, b0.max(0.0), b1.max(0.0), b2.max(0.0));
                    }
                }
            }
        }
    }

    let mut mask = vec![0u8; total_px];
    let mut rasterized_texels = 0usize;
    for (i, h) in hits.iter().enumerate() {
        if h.0 != u32::MAX {
            mask[i] = 1;
            rasterized_texels += 1;
        }
    }

    let mut albedo_rgb = vec![128u8; total_px * 3];
    let mut mr_rgb = vec![0u8; total_px * 3];
    let mut normal_rgb = vec![0u8; total_px * 3];
    for px in normal_rgb.as_chunks_mut::<3>().0 {
        px[0] = 128;
        px[1] = 128;
        px[2] = 255;
    }
    let mut ao_rgb = vec![255u8; total_px * 3];
    let mut height_buf = vec![0.5_f32; total_px];
    let has_emissive = compiled.emissive.is_some();
    let mut emissive_rgb = has_emissive.then(|| vec![0u8; total_px * 3]);

    let eval_row_range = |y_start: usize,
                          y_end: usize,
                          alb_slice: &mut [u8],
                          mr_slice: &mut [u8],
                          norm_slice: &mut [u8],
                          ao_slice: &mut [u8],
                          h_slice: &mut [f32],
                          mut em_slice: Option<&mut [u8]>| {
        let mut cache = vec![EvalVal::Scalar(0.0); compiled.nodes.len()];
        for y in y_start..y_end {
            let local_y = y - y_start;
            let v_uv = 1.0 - (y as f64 + 0.5) / res_f;
            for x in 0..res {
                let g_idx = y * res + x;
                let (tri_u32, b0, b1, b2) = hits[g_idx];
                if tri_u32 == u32::MAX {
                    continue;
                }
                let ti = tri_u32 as usize;
                let t = tri.mesh.triangles[ti];
                let p0 = tri.mesh.positions[t[0] as usize].map(f64::from);
                let p1 = tri.mesh.positions[t[1] as usize].map(f64::from);
                let p2 = tri.mesh.positions[t[2] as usize].map(f64::from);
                let pos = [
                    b0 * p0[0] + b1 * p1[0] + b2 * p2[0],
                    b0 * p0[1] + b1 * p1[1] + b2 * p2[1],
                    b0 * p0[2] + b1 * p1[2] + b2 * p2[2],
                ];
                let ns = corner_normals[ti];
                let n_raw = [
                    b0 * f64::from(ns[0][0]) + b1 * f64::from(ns[1][0]) + b2 * f64::from(ns[2][0]),
                    b0 * f64::from(ns[0][1]) + b1 * f64::from(ns[1][1]) + b2 * f64::from(ns[2][1]),
                    b0 * f64::from(ns[0][2]) + b1 * f64::from(ns[1][2]) + b2 * f64::from(ns[2][2]),
                ];
                let n_len = dot(n_raw, n_raw).sqrt().max(1e-12);
                let normal = [n_raw[0] / n_len, n_raw[1] / n_len, n_raw[2] / n_len];
                let curvature = b0 * curvatures[t[0] as usize]
                    + b1 * curvatures[t[1] as usize]
                    + b2 * curvatures[t[2] as usize];

                // Compute baked AO if needed.
                let baked_ao = if let Some(bvh_ref) = bvh.as_ref() {
                    let axis = if normal[0].abs() < 0.9 {
                        [1.0, 0.0, 0.0]
                    } else {
                        [0.0, 1.0, 0.0]
                    };
                    let u_raw = cross(axis, normal);
                    let u_len = dot(u_raw, u_raw).sqrt().max(1e-12);
                    let bu = [u_raw[0] / u_len, u_raw[1] / u_len, u_raw[2] / u_len];
                    let bv = cross(normal, bu);
                    let origin = [
                        pos[0] + normal[0] * ray_eps,
                        pos[1] + normal[1] * ray_eps,
                        pos[2] + normal[2] * ray_eps,
                    ];
                    let mut unoccluded = 0u32;
                    for s in &hemi_samples {
                        let dir = [
                            bu[0] * s[0] + bv[0] * s[1] + normal[0] * s[2],
                            bu[1] * s[0] + bv[1] * s[1] + normal[1] * s[2],
                            bu[2] * s[0] + bv[2] * s[1] + normal[2] * s[2],
                        ];
                        if bvh_ref
                            .closest_hit_pub(origin, dir, ray_eps, ao_radius)
                            .is_none()
                        {
                            unoccluded += 1;
                        }
                    }
                    f64::from(unoccluded) / f64::from(hemi_samples.len() as u32)
                } else {
                    1.0
                };

                let ctx = SampleCtx {
                    pos,
                    normal,
                    uv: [(x as f64 + 0.5) / res_f, v_uv],
                    curvature,
                    ao: baked_ao,
                    z_norm: ((pos[2] - z_min) / z_span).clamp(0.0, 1.0),
                };

                for i in 0..compiled.nodes.len() {
                    cache[i] = compiled.eval_node_at(i, ctx, &mut cache);
                }

                let alb = cache[compiled.base_color].as_vec3();
                let met = cache[compiled.metallic].as_scalar().clamp(0.0, 1.0);
                let rgh = cache[compiled.roughness].as_scalar().clamp(0.0, 1.0);
                let ao_val = compiled
                    .ao
                    .map_or(baked_ao, |i| cache[i].as_scalar())
                    .clamp(0.0, 1.0);

                let l_idx = local_y * res + x;
                let p3 = l_idx * 3;
                alb_slice[p3] = f64_to_u8(alb[0]);
                alb_slice[p3 + 1] = f64_to_u8(alb[1]);
                alb_slice[p3 + 2] = f64_to_u8(alb[2]);

                // glTF metallicRoughnessTexture: G = roughness, B = metallic
                mr_slice[p3] = 0;
                mr_slice[p3 + 1] = f64_to_u8(rgh);
                mr_slice[p3 + 2] = f64_to_u8(met);

                let ao_u8 = f64_to_u8(ao_val);
                ao_slice[p3] = ao_u8;
                ao_slice[p3 + 1] = ao_u8;
                ao_slice[p3 + 2] = ao_u8;

                if let Some(h_idx) = compiled.height {
                    h_slice[l_idx] = cache[h_idx].as_scalar() as f32;
                }
                if let Some(n_idx) = compiled.normal {
                    let tn = cache[n_idx].as_vec3();
                    let nl = dot(tn, tn).sqrt().max(1e-12);
                    norm_slice[p3] = f64_to_u8((tn[0] / nl) * 0.5 + 0.5);
                    norm_slice[p3 + 1] = f64_to_u8((tn[1] / nl) * 0.5 + 0.5);
                    norm_slice[p3 + 2] = f64_to_u8((tn[2] / nl) * 0.5 + 0.5);
                }
                if let (Some(e_idx), Some(es)) = (compiled.emissive, em_slice.as_deref_mut()) {
                    let em = cache[e_idx].as_vec3();
                    es[p3] = f64_to_u8(em[0]);
                    es[p3 + 1] = f64_to_u8(em[1]);
                    es[p3 + 2] = f64_to_u8(em[2]);
                }
            }
        }
    };

    #[cfg(not(target_arch = "wasm32"))]
    {
        let workers = std::thread::available_parallelism()
            .map(usize::from)
            .unwrap_or(1)
            .clamp(1, 16)
            .min(res);
        if workers > 1 {
            let rows_per_chunk = res.div_ceil(workers);
            let px_per_chunk = rows_per_chunk * res;
            std::thread::scope(|scope| {
                let mut alb_chunks = albedo_rgb.chunks_mut(px_per_chunk * 3);
                let mut mr_chunks = mr_rgb.chunks_mut(px_per_chunk * 3);
                let mut norm_chunks = normal_rgb.chunks_mut(px_per_chunk * 3);
                let mut ao_chunks = ao_rgb.chunks_mut(px_per_chunk * 3);
                let mut h_chunks = height_buf.chunks_mut(px_per_chunk);
                let mut em_chunks = emissive_rgb
                    .as_mut()
                    .map(|b| b.chunks_mut(px_per_chunk * 3));
                let mut y0 = 0usize;
                while let (Some(ac), Some(mc), Some(nc), Some(oc), Some(hc)) = (
                    alb_chunks.next(),
                    mr_chunks.next(),
                    norm_chunks.next(),
                    ao_chunks.next(),
                    h_chunks.next(),
                ) {
                    let ec = em_chunks.as_mut().and_then(Iterator::next);
                    let chunk_rows = hc.len() / res;
                    let y1 = y0 + chunk_rows;
                    scope.spawn(move || eval_row_range(y0, y1, ac, mc, nc, oc, hc, ec));
                    y0 = y1;
                }
            });
        } else {
            eval_row_range(
                0,
                res,
                &mut albedo_rgb,
                &mut mr_rgb,
                &mut normal_rgb,
                &mut ao_rgb,
                &mut height_buf,
                emissive_rgb.as_deref_mut(),
            );
        }
    }
    #[cfg(target_arch = "wasm32")]
    {
        eval_row_range(
            0,
            res,
            &mut albedo_rgb,
            &mut mr_rgb,
            &mut normal_rgb,
            &mut ao_rgb,
            &mut height_buf,
            emissive_rgb.as_deref_mut(),
        );
    }

    // If output.normal was omitted and output.height was provided, derive crisp tangent-space
    // normals via central-difference gradients over height_buf.
    if compiled.normal.is_none() && compiled.height.is_some() {
        let strength = f64::from(options.height_normal_strength);
        for y in 0..res {
            for x in 0..res {
                let idx = y * res + x;
                if mask[idx] == 0 {
                    continue;
                }
                let xm = if x > 0 && mask[y * res + (x - 1)] != 0 {
                    x - 1
                } else {
                    x
                };
                let xp = if x + 1 < res && mask[y * res + (x + 1)] != 0 {
                    x + 1
                } else {
                    x
                };
                let ym = if y > 0 && mask[(y - 1) * res + x] != 0 {
                    y - 1
                } else {
                    y
                };
                let yp = if y + 1 < res && mask[(y + 1) * res + x] != 0 {
                    y + 1
                } else {
                    y
                };
                let dx = (f64::from(height_buf[y * res + xp])
                    - f64::from(height_buf[y * res + xm]))
                    * strength;
                let dy = (f64::from(height_buf[yp * res + x])
                    - f64::from(height_buf[ym * res + x]))
                    * strength;
                let nx = -dx;
                let ny = dy;
                let nz = 1.0_f64;
                let len = (nx * nx + ny * ny + nz * nz).sqrt();
                let p3 = idx * 3;
                normal_rgb[p3] = f64_to_u8((nx / len) * 0.5 + 0.5);
                normal_rgb[p3 + 1] = f64_to_u8((ny / len) * 0.5 + 0.5);
                normal_rgb[p3 + 2] = f64_to_u8((nz / len) * 0.5 + 0.5);
            }
        }
    }

    // Frontier gutter dilation across all generated maps.
    if options.dilation_px > 0 {
        dilate_rgb_map(res, options.dilation_px, &mask, &mut albedo_rgb);
        dilate_rgb_map(res, options.dilation_px, &mask, &mut mr_rgb);
        dilate_rgb_map(res, options.dilation_px, &mask, &mut normal_rgb);
        dilate_rgb_map(res, options.dilation_px, &mask, &mut ao_rgb);
        if let Some(em) = emissive_rgb.as_mut() {
            dilate_rgb_map(res, options.dilation_px, &mask, em);
        }
    }

    let ao_gray: Vec<u8> = ao_rgb.as_chunks::<3>().0.iter().map(|p| p[0]).collect();
    let albedo_png = encode_rgb_png_pub(options.resolution, &albedo_rgb)?;
    let metallic_roughness_png = encode_rgb_png_pub(options.resolution, &mr_rgb)?;
    let normal_png = encode_rgb_png_pub(options.resolution, &normal_rgb)?;
    let ao_png = encode_rgb_png_pub(options.resolution, &ao_rgb)?;
    let emissive_png = match emissive_rgb.as_deref() {
        Some(buf) => Some(encode_rgb_png_pub(options.resolution, buf)?),
        None => None,
    };

    Ok(MaterialGraphMaps {
        resolution: options.resolution,
        albedo_png,
        metallic_roughness_png,
        normal_png,
        ao_png,
        emissive_png,
        albedo_rgb,
        metallic_roughness_rgb: mr_rgb,
        normal_rgb,
        ao_gray,
        emissive_rgb,
        coverage: (rasterized_texels as f64 / total_px as f64) as f32,
        rasterized_texels,
    })
}

// ============================================================================
// Starter Composable Material Graphs
// ============================================================================

/// Painted steel armor with procedural edge wear exposing raw metal on convex ridges,
/// crevice AO grime, and micro-surface bump height.
pub fn worn_painted_armor_graph() -> MaterialGraph {
    let mut nodes = BTreeMap::new();
    nodes.insert(
        "paint_color".into(),
        MatNode::ConstantColor {
            rgb: [0.16, 0.28, 0.38],
        },
    );
    nodes.insert(
        "steel_color".into(),
        MatNode::ConstantColor {
            rgb: [0.76, 0.78, 0.81],
        },
    );
    nodes.insert(
        "grime_color".into(),
        MatNode::ConstantColor {
            rgb: [0.09, 0.08, 0.07],
        },
    );
    nodes.insert(
        "wear_mask".into(),
        MatNode::EdgeWear {
            curvature_gain: 2.5,
            noise_scale: 6.0,
            noise_strength: 0.45,
            threshold: 0.35,
            seed: 42,
        },
    );
    nodes.insert("ao_raw".into(), MatNode::AoMask { power: 1.4 });
    nodes.insert(
        "grime_mask".into(),
        MatNode::Remap {
            input: "ao_raw".into(),
            in_min: 0.2,
            in_max: 0.85,
            out_min: 0.65,
            out_max: 0.0,
            clamp: true,
        },
    );
    nodes.insert(
        "worn_paint".into(),
        MatNode::BlendColor {
            mode: BlendMode::Mix,
            a: "paint_color".into(),
            b: "steel_color".into(),
            factor: "wear_mask".into(),
        },
    );
    nodes.insert(
        "final_albedo".into(),
        MatNode::BlendColor {
            mode: BlendMode::Mix,
            a: "worn_paint".into(),
            b: "grime_color".into(),
            factor: "grime_mask".into(),
        },
    );
    nodes.insert(
        "paint_metal".into(),
        MatNode::ConstantScalar { value: 0.15 },
    );
    nodes.insert("bare_metal".into(), MatNode::ConstantScalar { value: 0.92 });
    nodes.insert(
        "final_metallic".into(),
        MatNode::Math {
            op: MathOp::Lerp,
            a: "paint_metal".into(),
            b: "bare_metal".into(),
            factor: Some("wear_mask".into()),
        },
    );
    nodes.insert(
        "micro_noise".into(),
        MatNode::Fbm3D {
            scale: 10.0,
            octaves: 4,
            lacunarity: 2.0,
            gain: 0.5,
            seed: 7,
        },
    );
    nodes.insert(
        "final_roughness".into(),
        MatNode::Remap {
            input: "micro_noise".into(),
            in_min: 0.0,
            in_max: 1.0,
            out_min: 0.24,
            out_max: 0.58,
            clamp: true,
        },
    );
    nodes.insert(
        "final_normal".into(),
        MatNode::NormalFromHeight {
            height: "micro_noise".into(),
            strength: 1.2,
        },
    );

    MaterialGraph {
        nodes,
        output: OutputPbrPins {
            base_color: "final_albedo".into(),
            metallic: "final_metallic".into(),
            roughness: "final_roughness".into(),
            height: Some("micro_noise".into()),
            normal: Some("final_normal".into()),
            ao: Some("ao_raw".into()),
            emissive: None,
        },
    }
}

/// Fractured stone masonry with height-and-slope-driven moss accumulation and height normals.
pub fn mossy_carved_stone_graph() -> MaterialGraph {
    let mut nodes = BTreeMap::new();
    nodes.insert(
        "stone_height".into(),
        MatNode::StoneFracture {
            scale: 4.5,
            crack_width: 0.09,
            depth: 0.75,
            seed: 101,
        },
    );
    nodes.insert(
        "stone_ramp".into(),
        MatNode::ColorRamp {
            input: "stone_height".into(),
            stops: vec![
                ColorStop {
                    position: 0.0,
                    color: [0.16, 0.15, 0.14],
                },
                ColorStop {
                    position: 0.45,
                    color: [0.42, 0.40, 0.37],
                },
                ColorStop {
                    position: 1.0,
                    color: [0.64, 0.62, 0.58],
                },
            ],
        },
    );
    nodes.insert(
        "moss_color".into(),
        MatNode::ConstantColor {
            rgb: [0.18, 0.34, 0.13],
        },
    );
    nodes.insert(
        "moss_mask".into(),
        MatNode::HeightSlopeMask {
            height_min: 0.25,
            height_max: 0.9,
            slope_min: 0.45,
            slope_max: 0.92,
        },
    );
    nodes.insert(
        "final_albedo".into(),
        MatNode::BlendColor {
            mode: BlendMode::Mix,
            a: "stone_ramp".into(),
            b: "moss_color".into(),
            factor: "moss_mask".into(),
        },
    );
    nodes.insert("zero_metal".into(), MatNode::ConstantScalar { value: 0.0 });
    nodes.insert(
        "stone_rough".into(),
        MatNode::Remap {
            input: "stone_height".into(),
            in_min: 0.0,
            in_max: 1.0,
            out_min: 0.92,
            out_max: 0.68,
            clamp: true,
        },
    );
    nodes.insert("ao".into(), MatNode::AoMask { power: 1.1 });

    MaterialGraph {
        nodes,
        output: OutputPbrPins {
            base_color: "final_albedo".into(),
            metallic: "zero_metal".into(),
            roughness: "stone_rough".into(),
            height: Some("stone_height".into()),
            normal: None,
            ao: Some("ao".into()),
            emissive: None,
        },
    }
}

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
