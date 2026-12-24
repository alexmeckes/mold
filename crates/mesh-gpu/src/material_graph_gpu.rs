//! Pure-WGSL Compute Evaluator for [`MaterialGraph`] DAGs (`shaders/material_graph.wgsl`).
//!
//! Compiles any validated [`MaterialGraph`] (up to 64 nodes) into a compact flat bytecode
//! instruction stream (`Vec<GpuGraphOp>`) plus flattened `ColorRamp` stop table, and dispatches
//! `@compute @workgroup_size(8, 8, 1)` over up to `4096×4096` UV-rasterized texels with
//! automatic horizontal strip banding. Never silently falls back to CPU execution.

use crate::pbr_compute::{GpuPbrTexel, MAX_PBR_RESOLUTION};
use crate::{GpuContext, GpuError, MATERIAL_GRAPH_SHADER_SOURCE};
use bytemuck::{Pod, Zeroable};
use mesh_model::game::{
    BlendMode, MatNode, MaterialGraph, MaterialGraphOptions, MathOp, VoronoiMode,
};
use mesh_model::{PolyMesh, VertexId};
use std::collections::BTreeMap;

/// Maximum number of DAG nodes supported by [`GpuMaterialGraphEvaluator`].
pub const MAX_GPU_GRAPH_OPS: usize = 64;

const NO_REG: u32 = u32::MAX;

const OP_CONST_SCALAR: u32 = 0;
const OP_CONST_COLOR: u32 = 1;
const OP_WORLD_POS: u32 = 2;
const OP_WORLD_NORMAL: u32 = 3;
const OP_UV_COORD: u32 = 4;
const OP_NOISE_3D: u32 = 5;
const OP_FBM_3D: u32 = 6;
const OP_VORONOI_3D: u32 = 7;
const OP_TRIPLANAR: u32 = 8;
const OP_CURVATURE_MASK: u32 = 9;
const OP_AO_MASK: u32 = 10;
const OP_HEIGHT_SLOPE_MASK: u32 = 11;
const OP_EDGE_WEAR: u32 = 12;
const OP_FABRIC_WEAVE: u32 = 13;
const OP_LEATHER_GRAIN: u32 = 14;
const OP_STONE_FRACTURE: u32 = 15;
const OP_WOOD_RINGS: u32 = 16;
const OP_MATH: u32 = 17;
const OP_REMAP: u32 = 18;
const OP_COLOR_RAMP: u32 = 19;
const OP_BLEND_COLOR: u32 = 20;
const OP_NORMAL_FROM_HEIGHT: u32 = 21;
const OP_GRADIENT_Z: u32 = 22;

/// Uniform parameters matching `GraphParams` in `shaders/material_graph.wgsl` (64 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
struct GpuGraphParams {
    dims: [u32; 4],
    outputs_a: [u32; 4],
    outputs_b: [u32; 4],
    bounds_cfg: [f32; 4],
}

/// Flat std430 bytecode instruction matching `GpuGraphOp` in `shaders/material_graph.wgsl` (48 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct GpuGraphOp {
    pub meta: [u32; 4],
    pub p0: [f32; 4],
    pub p1: [f32; 4],
}

/// Compiled GPU bytecode program ready for dispatch on [`GpuMaterialGraphEvaluator`].
#[derive(Clone, Debug, PartialEq)]
pub struct CompiledGpuMaterialGraph {
    pub ops: Vec<GpuGraphOp>,
    /// Flattened `[position, r, g, b]` stops for all `ColorRamp` nodes.
    pub ramp_stops: Vec<[f32; 4]>,
    pub base_color_reg: u32,
    pub metallic_reg: u32,
    pub roughness_reg: u32,
    pub height_reg: Option<u32>,
    pub normal_reg: Option<u32>,
    pub ao_reg: Option<u32>,
    pub emissive_reg: Option<u32>,
}

impl CompiledGpuMaterialGraph {
    /// Validate and compile a [`MaterialGraph`] DAG into flat WGSL bytecode instructions.
    pub fn compile(graph: &MaterialGraph) -> Result<Self, GpuError> {
        let order = graph.validate().map_err(GpuError::Model)?;
        if order.len() > MAX_GPU_GRAPH_OPS {
            return Err(GpuError::Capacity(format!(
                "MaterialGraph has {} nodes, exceeding MAX_GPU_GRAPH_OPS ({MAX_GPU_GRAPH_OPS})",
                order.len()
            )));
        }

        let mut idx_map: BTreeMap<&str, u32> = BTreeMap::new();
        for (i, name) in order.iter().enumerate() {
            idx_map.insert(name.as_str(), i as u32);
        }

        let mut ops = Vec::with_capacity(order.len());
        let mut ramp_stops: Vec<[f32; 4]> = Vec::new();

        for name in &order {
            let op = match &graph.nodes[name] {
                MatNode::ConstantScalar { value } => GpuGraphOp {
                    meta: [OP_CONST_SCALAR, 0, 0, 0],
                    p0: [*value, 0.0, 0.0, 0.0],
                    p1: [0.0; 4],
                },
                MatNode::ConstantColor { rgb } => GpuGraphOp {
                    meta: [OP_CONST_COLOR, 0, 0, 0],
                    p0: [rgb[0], rgb[1], rgb[2], 1.0],
                    p1: [0.0; 4],
                },
                MatNode::WorldPosition => GpuGraphOp {
                    meta: [OP_WORLD_POS, 0, 0, 0],
                    p0: [0.0; 4],
                    p1: [0.0; 4],
                },
                MatNode::WorldNormal => GpuGraphOp {
                    meta: [OP_WORLD_NORMAL, 0, 0, 0],
                    p0: [0.0; 4],
                    p1: [0.0; 4],
                },
                MatNode::UvCoord => GpuGraphOp {
                    meta: [OP_UV_COORD, 0, 0, 0],
                    p0: [0.0; 4],
                    p1: [0.0; 4],
                },
                MatNode::GradientZ => GpuGraphOp {
                    meta: [OP_GRADIENT_Z, 0, 0, 0],
                    p0: [0.0; 4],
                    p1: [0.0; 4],
                },
                MatNode::Noise3D { scale, seed } => GpuGraphOp {
                    meta: [OP_NOISE_3D, 0, 0, *seed],
                    p0: [*scale, 0.0, 0.0, 0.0],
                    p1: [0.0; 4],
                },
                MatNode::Fbm3D {
                    scale,
                    octaves,
                    lacunarity,
                    gain,
                    seed,
                } => GpuGraphOp {
                    meta: [OP_FBM_3D, *octaves, 0, *seed],
                    p0: [*scale, *lacunarity, *gain, 0.0],
                    p1: [0.0; 4],
                },
                MatNode::Voronoi3D {
                    scale,
                    jitter,
                    mode,
                    seed,
                } => {
                    let mode_u32 = match mode {
                        VoronoiMode::F1 => 0,
                        VoronoiMode::F2MinusF1 => 1,
                        VoronoiMode::CellId => 2,
                    };
                    GpuGraphOp {
                        meta: [OP_VORONOI_3D, mode_u32, 0, *seed],
                        p0: [*scale, *jitter, 0.0, 0.0],
                        p1: [0.0; 4],
                    }
                }
                MatNode::Triplanar {
                    source,
                    scale,
                    sharpness,
                } => GpuGraphOp {
                    meta: [OP_TRIPLANAR, idx_map[source.as_str()], 0, 0],
                    p0: [*scale, *sharpness, 0.0, 0.0],
                    p1: [0.0; 4],
                },
                MatNode::CurvatureMask { gain, bias } => GpuGraphOp {
                    meta: [OP_CURVATURE_MASK, 0, 0, 0],
                    p0: [*gain, *bias, 0.0, 0.0],
                    p1: [0.0; 4],
                },
                MatNode::AoMask { power } => GpuGraphOp {
                    meta: [OP_AO_MASK, 0, 0, 0],
                    p0: [*power, 0.0, 0.0, 0.0],
                    p1: [0.0; 4],
                },
                MatNode::HeightSlopeMask {
                    height_min,
                    height_max,
                    slope_min,
                    slope_max,
                } => GpuGraphOp {
                    meta: [OP_HEIGHT_SLOPE_MASK, 0, 0, 0],
                    p0: [*height_min, *height_max, *slope_min, *slope_max],
                    p1: [0.0; 4],
                },
                MatNode::EdgeWear {
                    curvature_gain,
                    noise_scale,
                    noise_strength,
                    threshold,
                    seed,
                } => GpuGraphOp {
                    meta: [OP_EDGE_WEAR, 0, 0, *seed],
                    p0: [*curvature_gain, *noise_scale, *noise_strength, *threshold],
                    p1: [0.0; 4],
                },
                MatNode::FabricWeave {
                    scale,
                    thread_width,
                    contrast,
                } => GpuGraphOp {
                    meta: [OP_FABRIC_WEAVE, 0, 0, 0],
                    p0: [*scale, *thread_width, *contrast, 0.0],
                    p1: [0.0; 4],
                },
                MatNode::LeatherGrain {
                    scale,
                    pore_depth,
                    seed,
                } => GpuGraphOp {
                    meta: [OP_LEATHER_GRAIN, 0, 0, *seed],
                    p0: [*scale, *pore_depth, 0.0, 0.0],
                    p1: [0.0; 4],
                },
                MatNode::StoneFracture {
                    scale,
                    crack_width,
                    depth,
                    seed,
                } => GpuGraphOp {
                    meta: [OP_STONE_FRACTURE, 0, 0, *seed],
                    p0: [*scale, *crack_width, *depth, 0.0],
                    p1: [0.0; 4],
                },
                MatNode::WoodRings {
                    scale,
                    ring_frequency,
                    turbulence,
                    seed,
                } => GpuGraphOp {
                    meta: [OP_WOOD_RINGS, 0, 0, *seed],
                    p0: [*scale, *ring_frequency, *turbulence, 0.0],
                    p1: [0.0; 4],
                },
                MatNode::Math { op, a, b, factor } => {
                    let op_u32: u32 = match op {
                        MathOp::Add => 0,
                        MathOp::Sub => 1,
                        MathOp::Mul => 2,
                        MathOp::Lerp => 3,
                        MathOp::Min => 4,
                        MathOp::Max => 5,
                        MathOp::Pow => 6,
                    };
                    let f_reg = factor.as_ref().map_or(NO_REG, |f| idx_map[f.as_str()]);
                    GpuGraphOp {
                        meta: [OP_MATH, idx_map[a.as_str()], idx_map[b.as_str()], f_reg],
                        p0: [f32::from_bits(op_u32), 0.0, 0.0, 0.0],
                        p1: [0.0; 4],
                    }
                }
                MatNode::Remap {
                    input,
                    in_min,
                    in_max,
                    out_min,
                    out_max,
                    clamp,
                } => GpuGraphOp {
                    meta: [OP_REMAP, idx_map[input.as_str()], u32::from(*clamp), 0],
                    p0: [*in_min, *in_max, *out_min, *out_max],
                    p1: [0.0; 4],
                },
                MatNode::ColorRamp { input, stops } => {
                    let mut sorted = stops.clone();
                    sorted.sort_by(|a, b| a.position.total_cmp(&b.position));
                    let offset = ramp_stops.len() as u32;
                    for s in &sorted {
                        ramp_stops.push([s.position, s.color[0], s.color[1], s.color[2]]);
                    }
                    GpuGraphOp {
                        meta: [
                            OP_COLOR_RAMP,
                            idx_map[input.as_str()],
                            offset,
                            sorted.len() as u32,
                        ],
                        p0: [0.0; 4],
                        p1: [0.0; 4],
                    }
                }
                MatNode::BlendColor { mode, a, b, factor } => {
                    let mode_u32: u32 = match mode {
                        BlendMode::Mix => 0,
                        BlendMode::Multiply => 1,
                        BlendMode::Overlay => 2,
                        BlendMode::Screen => 3,
                    };
                    GpuGraphOp {
                        meta: [
                            OP_BLEND_COLOR,
                            idx_map[a.as_str()],
                            idx_map[b.as_str()],
                            idx_map[factor.as_str()],
                        ],
                        p0: [f32::from_bits(mode_u32), 0.0, 0.0, 0.0],
                        p1: [0.0; 4],
                    }
                }
                MatNode::NormalFromHeight { height, strength } => GpuGraphOp {
                    meta: [OP_NORMAL_FROM_HEIGHT, idx_map[height.as_str()], 0, 0],
                    p0: [*strength, 0.0, 0.0, 0.0],
                    p1: [0.0; 4],
                },
            };
            ops.push(op);
        }

        Ok(Self {
            ops,
            ramp_stops,
            base_color_reg: idx_map[graph.output.base_color.as_str()],
            metallic_reg: idx_map[graph.output.metallic.as_str()],
            roughness_reg: idx_map[graph.output.roughness.as_str()],
            height_reg: graph.output.height.as_ref().map(|s| idx_map[s.as_str()]),
            normal_reg: graph.output.normal.as_ref().map(|s| idx_map[s.as_str()]),
            ao_reg: graph.output.ao.as_ref().map(|s| idx_map[s.as_str()]),
            emissive_reg: graph.output.emissive.as_ref().map(|s| idx_map[s.as_str()]),
        })
    }
}

/// Raw GPU-evaluated MaterialGraph pixel buffers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaterialGraphGpuOutput {
    pub width: u32,
    pub height: u32,
    /// `width * height * 4` bytes (RGBA8).
    pub albedo_rgba: Vec<u8>,
    /// `width * height * 4` bytes (glTF 2.0 RGBA8: G = roughness, B = metallic).
    pub mr_rgba: Vec<u8>,
    /// `width * height * 4` bytes (OpenGL tangent-space normal RGBA8).
    pub normal_rgba: Vec<u8>,
    /// `width * height` bytes (8-bit ambient occlusion).
    pub ao_gray: Vec<u8>,
    /// Optional `width * height * 4` bytes (RGBA8) when `output.emissive` is present.
    pub emissive_rgba: Option<Vec<u8>>,
    /// Number of valid UV-rasterized texels evaluated.
    pub rasterized_texels: usize,
}

/// GPU [`MaterialGraph`] bytecode compute pipeline (`shaders/material_graph.wgsl`).
pub struct GpuMaterialGraphEvaluator {
    owner: u64,
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::ComputePipeline,
}

impl GpuMaterialGraphEvaluator {
    /// Compile and validate `shaders/material_graph.wgsl` on the configured GPU context.
    pub fn new(ctx: &GpuContext) -> Result<Self, GpuError> {
        let scopes = crate::error_scopes(&ctx.device);
        let entry = |binding: u32, ty: wgpu::BindingType| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty,
            count: None,
        };
        let uniform = wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let ro_storage = wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let rw_storage = wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: false },
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let layout = ctx
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("material graph compute layout"),
                entries: &[
                    entry(0, uniform),
                    entry(1, ro_storage),
                    entry(2, ro_storage),
                    entry(3, ro_storage),
                    entry(4, ro_storage),
                    entry(5, rw_storage),
                    entry(6, rw_storage),
                    entry(7, rw_storage),
                    entry(8, rw_storage),
                    entry(9, rw_storage),
                ],
            });
        let shader = ctx
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("material_graph.wgsl"),
                source: wgpu::ShaderSource::Wgsl(MATERIAL_GRAPH_SHADER_SOURCE.into()),
            });
        let pipeline_layout = ctx
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("material graph pipeline layout"),
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            });
        let pipeline = ctx
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("eval_material_graph"),
                layout: Some(&pipeline_layout),
                module: &shader,
                entry_point: Some("eval_material_graph"),
                compilation_options: Default::default(),
                cache: None,
            });
        pollster::block_on(crate::finish_scopes(scopes))?;
        Ok(Self {
            owner: ctx.id,
            layout,
            pipeline,
        })
    }

    /// Evaluate a [`MaterialGraph`] on the GPU over pre-rasterized UV texels.
    #[allow(clippy::too_many_arguments)]
    pub fn evaluate_texels(
        &self,
        ctx: &GpuContext,
        width: u32,
        height: u32,
        texels: &[GpuPbrTexel],
        ao_values: Option<&[f32]>,
        graph: &MaterialGraph,
        z_bounds: (f32, f32),
        options: &MaterialGraphOptions,
    ) -> Result<MaterialGraphGpuOutput, GpuError> {
        if self.owner != ctx.id {
            return Err(GpuError::Invalid(
                "MaterialGraph evaluator belongs to a different GPU context".into(),
            ));
        }
        if width == 0 || height == 0 || width > MAX_PBR_RESOLUTION || height > MAX_PBR_RESOLUTION {
            return Err(GpuError::Capacity(format!(
                "MaterialGraph resolution {width}x{height} out of range 1..={MAX_PBR_RESOLUTION}"
            )));
        }
        let total = (width as usize) * (height as usize);
        if texels.len() != total {
            return Err(GpuError::Invalid(format!(
                "expected {total} texels for {width}x{height}, got {}",
                texels.len()
            )));
        }
        if let Some(ao) = ao_values
            && ao.len() != total
        {
            return Err(GpuError::Invalid(format!(
                "expected {total} AO values, got {}",
                ao.len()
            )));
        }

        let compiled = CompiledGpuMaterialGraph::compile(graph)?;
        let ops_buf = ctx.init(bytemuck::cast_slice(&compiled.ops), "mg_ops");
        let stops_upload = if compiled.ramp_stops.is_empty() {
            vec![[0.0f32; 4]]
        } else {
            compiled.ramp_stops.clone()
        };
        let stops_buf = ctx.init(bytemuck::cast_slice(&stops_upload), "mg_ramp_stops");

        let max_binding = ctx.limits().max_storage_buffer_binding_size as usize;
        let row_texel_bytes = (width as usize) * std::mem::size_of::<GpuPbrTexel>();
        let target_band_bytes = max_binding.min(48 * 1024 * 1024);
        let max_band_rows = (target_band_bytes / row_texel_bytes.max(1))
            .max(1)
            .min(height as usize) as u32;

        let mut albedo_rgba = Vec::with_capacity(total * 4);
        let mut mr_rgba = Vec::with_capacity(total * 4);
        let mut normal_rgba = Vec::with_capacity(total * 4);
        let mut ao_gray = Vec::with_capacity(total);
        let has_emissive = compiled.emissive_reg.is_some();
        let mut emissive_rgba = if has_emissive {
            Vec::with_capacity(total * 4)
        } else {
            Vec::new()
        };
        let rasterized_texels = texels.iter().filter(|t| t.valid != 0).count();

        let z_min = z_bounds.0;
        let z_span = (z_bounds.1 - z_bounds.0).max(1.0e-5);
        let world_step = (1.0 / (width.max(height) as f32)).clamp(1.0e-4, 0.01);

        let mut y_offset = 0u32;
        while y_offset < height {
            let band_h = (height - y_offset).min(max_band_rows);
            let band_texels = (width as usize) * (band_h as usize);
            let start = (y_offset as usize) * (width as usize);
            let end = start + band_texels;

            let ao_owned: Vec<f32>;
            let ao_slice: &[f32] = match ao_values {
                Some(v) => &v[start..end],
                None => {
                    ao_owned = vec![1.0f32; band_texels];
                    &ao_owned
                }
            };

            let params = GpuGraphParams {
                dims: [width, band_h, y_offset, height],
                outputs_a: [
                    compiled.ops.len() as u32,
                    compiled.base_color_reg,
                    compiled.metallic_reg,
                    compiled.roughness_reg,
                ],
                outputs_b: [
                    compiled.height_reg.unwrap_or(NO_REG),
                    compiled.normal_reg.unwrap_or(NO_REG),
                    compiled.ao_reg.unwrap_or(NO_REG),
                    compiled.emissive_reg.unwrap_or(NO_REG),
                ],
                bounds_cfg: [
                    z_min,
                    1.0 / z_span,
                    options.height_normal_strength.max(0.0),
                    world_step,
                ],
            };

            let out_u32_bytes = ctx.bytes(band_texels, 4)?;
            let scopes = crate::error_scopes(&ctx.device);
            let params_buf = ctx.init_uniform(bytemuck::bytes_of(&params), "mg_params");
            let texels_buf = ctx.init(bytemuck::cast_slice(&texels[start..end]), "mg_texels");
            let ao_in_buf = ctx.init(bytemuck::cast_slice(ao_slice), "mg_ao_in");
            let albedo_buf = ctx.allocate(out_u32_bytes, "mg_albedo_out");
            let mr_buf = ctx.allocate(out_u32_bytes, "mg_mr_out");
            let normal_buf = ctx.allocate(out_u32_bytes, "mg_normal_out");
            let ao_out_buf = ctx.allocate(out_u32_bytes, "mg_ao_out");
            let emissive_buf = ctx.allocate(out_u32_bytes, "mg_emissive_out");

            let bind_group = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("material graph bind group"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: params_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: texels_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: ao_in_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: ops_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: stops_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: albedo_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 6,
                        resource: mr_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 7,
                        resource: normal_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 8,
                        resource: ao_out_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 9,
                        resource: emissive_buf.as_entire_binding(),
                    },
                ],
            });

            let mut encoder = ctx.device.create_command_encoder(&Default::default());
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("eval_material_graph"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.dispatch_workgroups(width.div_ceil(8), band_h.div_ceil(8), 1);
            }
            ctx.queue.submit([encoder.finish()]);
            pollster::block_on(crate::finish_scopes(scopes))?;

            let albedo_raw = ctx.read(&albedo_buf, out_u32_bytes)?;
            let mr_raw = ctx.read(&mr_buf, out_u32_bytes)?;
            let normal_raw = ctx.read(&normal_buf, out_u32_bytes)?;
            let ao_raw = ctx.read(&ao_out_buf, out_u32_bytes)?;

            albedo_rgba.extend_from_slice(&albedo_raw);
            mr_rgba.extend_from_slice(&mr_raw);
            normal_rgba.extend_from_slice(&normal_raw);
            for px in ao_raw.as_chunks::<4>().0 {
                ao_gray.push(px[0]);
            }
            if has_emissive {
                let em_raw = ctx.read(&emissive_buf, out_u32_bytes)?;
                emissive_rgba.extend_from_slice(&em_raw);
            }

            y_offset += band_h;
        }

        Ok(MaterialGraphGpuOutput {
            width,
            height,
            albedo_rgba,
            mr_rgba,
            normal_rgba,
            ao_gray,
            emissive_rgba: if has_emissive {
                Some(emissive_rgba)
            } else {
                None
            },
            rasterized_texels,
        })
    }
}

/// Rasterize UV0 texels for `mesh` with smooth per-vertex curvature normalized to `[0, 1]`
/// (`0.5` = flat, `> 0.5` = convex, `< 0.5` = concave) and return `(texels, (z_min, z_max))`.
pub fn rasterize_mesh_uv_texels_for_graph(
    mesh: &PolyMesh,
    width: u32,
    height: u32,
) -> Result<(Vec<GpuPbrTexel>, (f32, f32)), GpuError> {
    if width == 0 || height == 0 || width > MAX_PBR_RESOLUTION || height > MAX_PBR_RESOLUTION {
        return Err(GpuError::Invalid(format!(
            "invalid MaterialGraph UV rasterization dimensions {width}x{height}"
        )));
    }
    let mut z_min = f32::INFINITY;
    let mut z_max = f32::NEG_INFINITY;
    for p in mesh.vertices.values() {
        z_min = z_min.min(p[2]);
        z_max = z_max.max(p[2]);
    }
    if !z_min.is_finite() || !z_max.is_finite() {
        z_min = 0.0;
        z_max = 1.0;
    }

    // Compute per-vertex smooth normal and discrete mean-curvature estimate in [0, 1].
    let mut v_norm: BTreeMap<VertexId, [f64; 3]> = BTreeMap::new();
    let mut v_nbrs: BTreeMap<VertexId, Vec<VertexId>> = BTreeMap::new();
    for face in mesh.faces.values() {
        let n = face.vertices.len();
        if n < 3 {
            continue;
        }
        let Some(&p0) = mesh.vertices.get(&face.vertices[0]) else {
            return Err(GpuError::Invalid("face references missing vertex".into()));
        };
        for i in 0..n {
            let a = face.vertices[i];
            let b = face.vertices[(i + 1) % n];
            v_nbrs.entry(a).or_default().push(b);
            v_nbrs.entry(b).or_default().push(a);
        }
        for i in 1..(n - 1) {
            let (Some(&p1), Some(&p2)) = (
                mesh.vertices.get(&face.vertices[i]),
                mesh.vertices.get(&face.vertices[i + 1]),
            ) else {
                return Err(GpuError::Invalid("face references missing vertex".into()));
            };
            let e1 = [
                f64::from(p1[0] - p0[0]),
                f64::from(p1[1] - p0[1]),
                f64::from(p1[2] - p0[2]),
            ];
            let e2 = [
                f64::from(p2[0] - p0[0]),
                f64::from(p2[1] - p0[1]),
                f64::from(p2[2] - p0[2]),
            ];
            let cr = [
                e1[1] * e2[2] - e1[2] * e2[1],
                e1[2] * e2[0] - e1[0] * e2[2],
                e1[0] * e2[1] - e1[1] * e2[0],
            ];
            for vid in [face.vertices[0], face.vertices[i], face.vertices[i + 1]] {
                let s = v_norm.entry(vid).or_insert([0.0; 3]);
                s[0] += cr[0];
                s[1] += cr[1];
                s[2] += cr[2];
            }
        }
    }

    let mut unit_norm: BTreeMap<VertexId, [f64; 3]> = BTreeMap::new();
    for (vid, n) in v_norm {
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        unit_norm.insert(
            vid,
            if l > 1e-12 {
                [n[0] / l, n[1] / l, n[2] / l]
            } else {
                [0.0, 0.0, 1.0]
            },
        );
    }

    let mut v_curv: BTreeMap<VertexId, f32> = BTreeMap::new();
    for (&vid, &pos) in &mesh.vertices {
        let Some(nbrs) = v_nbrs.get(&vid) else {
            v_curv.insert(vid, 0.5);
            continue;
        };
        let n = unit_norm.get(&vid).copied().unwrap_or([0.0, 0.0, 1.0]);
        let mut avg = [0.0_f64; 3];
        let mut edge_len_sum = 0.0_f64;
        let mut cnt = 0.0_f64;
        for &nb in nbrs {
            if let Some(&np) = mesh.vertices.get(&nb) {
                let dx = f64::from(np[0] - pos[0]);
                let dy = f64::from(np[1] - pos[1]);
                let dz = f64::from(np[2] - pos[2]);
                avg[0] += dx;
                avg[1] += dy;
                avg[2] += dz;
                edge_len_sum += (dx * dx + dy * dy + dz * dz).sqrt();
                cnt += 1.0;
            }
        }
        let c = if cnt > 0.0 && edge_len_sum > 1e-8 {
            let d = [avg[0] / cnt, avg[1] / cnt, avg[2] / cnt];
            let avg_edge = (edge_len_sum / cnt).max(1e-6);
            // Normalized discrete mean curvature: smooth spheres stay gentle (~0.55), sharp bevels peak (~0.8+).
            let signed = -(d[0] * n[0] + d[1] * n[1] + d[2] * n[2]) / avg_edge;
            (0.5 + signed * 0.5).clamp(0.0, 1.0) as f32
        } else {
            0.5
        };
        v_curv.insert(vid, c);
    }

    let w = width as usize;
    let h = height as usize;
    let mut texels = vec![GpuPbrTexel::zeroed(); w * h];

    for face in mesh.faces.values() {
        if face.vertices.len() < 3 || face.corner_uvs.len() != face.vertices.len() {
            continue;
        }
        let id0 = face.vertices[0];
        let Some(&p0) = mesh.vertices.get(&id0) else {
            continue;
        };
        let uv0 = face.corner_uvs[0];
        let k0 = v_curv.get(&id0).copied().unwrap_or(0.5);
        for i in 1..(face.vertices.len() - 1) {
            let id1 = face.vertices[i];
            let id2 = face.vertices[i + 1];
            let (Some(&p1), Some(&p2)) = (mesh.vertices.get(&id1), mesh.vertices.get(&id2)) else {
                continue;
            };
            let uv1 = face.corner_uvs[i];
            let uv2 = face.corner_uvs[i + 1];
            let k1 = v_curv.get(&id1).copied().unwrap_or(0.5);
            let k2 = v_curv.get(&id2).copied().unwrap_or(0.5);

            let e1 = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
            let e2 = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
            let cr = [
                e1[1] * e2[2] - e1[2] * e2[1],
                e1[2] * e2[0] - e1[0] * e2[2],
                e1[0] * e2[1] - e1[1] * e2[0],
            ];
            let n_len = (cr[0] * cr[0] + cr[1] * cr[1] + cr[2] * cr[2]).sqrt();
            if n_len < 1e-10 {
                continue;
            }
            let normal = [cr[0] / n_len, cr[1] / n_len, cr[2] / n_len];

            let du1 = uv1[0] - uv0[0];
            let dv1 = uv1[1] - uv0[1];
            let du2 = uv2[0] - uv0[0];
            let dv2 = uv2[1] - uv0[1];
            let det = du1 * dv2 - du2 * dv1;
            let tangent = if det.abs() > 1e-10 {
                let inv = 1.0 / det;
                let tx = (e1[0] * dv2 - e2[0] * dv1) * inv;
                let ty = (e1[1] * dv2 - e2[1] * dv1) * inv;
                let tz = (e1[2] * dv2 - e2[2] * dv1) * inv;
                let tl = (tx * tx + ty * ty + tz * tz).sqrt();
                if tl > 1e-8 {
                    [tx / tl, ty / tl, tz / tl]
                } else {
                    [1.0, 0.0, 0.0]
                }
            } else {
                [1.0, 0.0, 0.0]
            };
            let handedness = if det >= 0.0 { 1.0 } else { -1.0 };

            let x0 = uv0[0] * width as f32;
            let y0 = (1.0 - uv0[1]) * height as f32;
            let x1 = uv1[0] * width as f32;
            let y1 = (1.0 - uv1[1]) * height as f32;
            let x2 = uv2[0] * width as f32;
            let y2 = (1.0 - uv2[1]) * height as f32;

            let area = (x1 - x0) * (y2 - y0) - (x2 - x0) * (y1 - y0);
            if area.abs() < 1e-8 {
                continue;
            }
            let inv_area = 1.0 / area;

            let min_x = x0.min(x1).min(x2).floor().max(0.0) as usize;
            let max_x = (x0.max(x1).max(x2).ceil().min((width - 1) as f32)).max(0.0) as usize;
            let min_y = y0.min(y1).min(y2).floor().max(0.0) as usize;
            let max_y = (y0.max(y1).max(y2).ceil().min((height - 1) as f32)).max(0.0) as usize;

            for py in min_y..=max_y {
                let fy = py as f32 + 0.5;
                for px in min_x..=max_x {
                    let fx = px as f32 + 0.5;
                    let w0 = ((x1 - fx) * (y2 - fy) - (x2 - fx) * (y1 - fy)) * inv_area;
                    let w1 = ((x2 - fx) * (y0 - fy) - (x0 - fx) * (y2 - fy)) * inv_area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 >= -1e-4 && w1 >= -1e-4 && w2 >= -1e-4 {
                        texels[py * w + px] = GpuPbrTexel {
                            world_pos: [
                                p0[0] * w0 + p1[0] * w1 + p2[0] * w2,
                                p0[1] * w0 + p1[1] * w1 + p2[1] * w2,
                                p0[2] * w0 + p1[2] * w1 + p2[2] * w2,
                            ],
                            valid: 1,
                            normal,
                            curvature: (k0 * w0 + k1 * w1 + k2 * w2).clamp(0.0, 1.0),
                            tangent,
                            handedness,
                        };
                    }
                }
            }
        }
    }

    Ok((texels, (z_min, z_max)))
}
