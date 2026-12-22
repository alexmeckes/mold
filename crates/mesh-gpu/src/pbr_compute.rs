//! WGSL 2K/4K Procedural PBR Texture Synthesizer (`shaders/pbr_synth.wgsl`).
//!
//! Dispatches `@compute @workgroup_size(8, 8, 1)` over UV-rasterized world-space texels up to
//! `4096×4096`, automatically banding horizontal strips so storage bindings stay within device
//! limits. Never silently falls back to CPU execution.

use crate::{GpuContext, GpuError, PBR_SYNTH_SHADER_SOURCE};
use bytemuck::{Pod, Zeroable};
use mesh_model::{
    PolyMesh,
    game::synth::{DecalKind, DecalSpec, MaterialPreset, MaterialSynthOptions, TopCoatKind},
};

/// Maximum texture dimension supported by [`GpuPbrSynthesizer`].
pub const MAX_PBR_RESOLUTION: u32 = 4096;
/// Maximum number of 3D-projected SDF decals per synthesis pass.
pub const MAX_GPU_DECALS: usize = 32;

/// Uniform parameters matching `PbrParams` in `shaders/pbr_synth.wgsl` (96 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct GpuPbrParams {
    /// `[width, band_height, y_offset, full_height]`.
    pub dims: [u32; 4],
    /// `[preset, seed, top_coat, decal_count]`.
    pub modes: [u32; 4],
    /// `[scale, wear_amount, grime_amount, bump_strength]`.
    pub material_a: [f32; 4],
    /// `[roughness_bias, top_coat_amount, top_coat_threshold, has_base_color]`.
    pub material_b: [f32; 4],
    /// `[base_r, base_g, base_b, has_secondary_color]`.
    pub base_color_override: [f32; 4],
    /// `[sec_r, sec_g, sec_b, texel_world_step]`.
    pub secondary_color_override: [f32; 4],
}

/// UV-rasterized world-space surface sample matching `PbrTexel` in `shaders/pbr_synth.wgsl` (48 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct GpuPbrTexel {
    pub world_pos: [f32; 3],
    pub valid: u32,
    pub normal: [f32; 3],
    pub curvature: f32,
    pub tangent: [f32; 3],
    pub handedness: f32,
}

/// GPU 3D-projected decal descriptor matching `GpuDecal` in `shaders/pbr_synth.wgsl` (80 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct GpuDecal {
    pub pos_radius: [f32; 4],
    pub normal_depth: [f32; 4],
    pub tangent_opacity: [f32; 4],
    pub color_kind: [f32; 4],
    pub mr_rot: [f32; 4],
}

impl GpuDecal {
    /// Convert a [`DecalSpec`] into a std430-aligned [`GpuDecal`].
    pub fn from_spec(spec: &DecalSpec) -> Self {
        let n_len = (spec.normal[0] * spec.normal[0]
            + spec.normal[1] * spec.normal[1]
            + spec.normal[2] * spec.normal[2])
            .sqrt();
        let n = if n_len > 1e-8 {
            [
                spec.normal[0] / n_len,
                spec.normal[1] / n_len,
                spec.normal[2] / n_len,
            ]
        } else {
            [0.0, 0.0, 1.0]
        };
        let axis = if n[0].abs() < 0.9 {
            [1.0f32, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let tu_raw = [
            axis[1] * n[2] - axis[2] * n[1],
            axis[2] * n[0] - axis[0] * n[2],
            axis[0] * n[1] - axis[1] * n[0],
        ];
        let tu_len = (tu_raw[0] * tu_raw[0] + tu_raw[1] * tu_raw[1] + tu_raw[2] * tu_raw[2])
            .sqrt()
            .max(1e-8);
        let tu = [tu_raw[0] / tu_len, tu_raw[1] / tu_len, tu_raw[2] / tu_len];

        let kind_u32: u32 = match spec.kind {
            DecalKind::BoltRing => 0,
            DecalKind::VentGrille => 1,
            DecalKind::WarningStripe => 2,
            DecalKind::CrackImpact => 3,
            DecalKind::ScorchMark => 4,
            DecalKind::CarvedRune => 5,
            DecalKind::PanelSeam => 6,
        };
        let mut flags = 0u32;
        if spec.color.is_some() {
            flags |= 1 << 0;
        }
        if spec.metallic.is_some() {
            flags |= 1 << 1;
        }
        if spec.roughness.is_some() {
            flags |= 1 << 2;
        }
        let packed = kind_u32 | (flags << 8);
        let col = spec.color.unwrap_or([0.0; 3]);
        let rad = spec.rotation_deg.to_radians();
        Self {
            pos_radius: [
                spec.position[0],
                spec.position[1],
                spec.position[2],
                spec.radius.max(1e-4),
            ],
            normal_depth: [n[0], n[1], n[2], spec.depth.max(1e-4)],
            tangent_opacity: [tu[0], tu[1], tu[2], spec.opacity.clamp(0.0, 1.0)],
            color_kind: [col[0], col[1], col[2], f32::from_bits(packed)],
            mr_rot: [
                spec.metallic.unwrap_or(0.0),
                spec.roughness.unwrap_or(0.5),
                rad.cos(),
                rad.sin(),
            ],
        }
    }
}

/// Raw GPU-synthesized PBR pixel buffers ready for PNG encoding or direct GPU texture upload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PbrComputeOutput {
    pub width: u32,
    pub height: u32,
    /// `width * height * 4` bytes (RGBA8).
    pub albedo_rgba: Vec<u8>,
    /// `width * height * 4` bytes (glTF 2.0 RGBA8: G = roughness, B = metallic).
    pub mr_rgba: Vec<u8>,
    /// `width * height * 4` bytes (tangent-space normal RGBA8).
    pub normal_rgba: Vec<u8>,
    /// `width * height` bytes (8-bit ambient occlusion).
    pub ao_gray: Vec<u8>,
}

/// GPU procedural PBR texture synthesis compute pipeline (`shaders/pbr_synth.wgsl`).
pub struct GpuPbrSynthesizer {
    owner: u64,
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::ComputePipeline,
}

impl GpuPbrSynthesizer {
    /// Compile and validate `shaders/pbr_synth.wgsl` on the configured GPU context.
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
                label: Some("pbr synth compute layout"),
                entries: &[
                    entry(0, uniform),
                    entry(1, ro_storage),
                    entry(2, ro_storage),
                    entry(3, ro_storage),
                    entry(4, rw_storage),
                    entry(5, rw_storage),
                    entry(6, rw_storage),
                    entry(7, rw_storage),
                ],
            });
        let shader = ctx
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("pbr_synth.wgsl"),
                source: wgpu::ShaderSource::Wgsl(PBR_SYNTH_SHADER_SOURCE.into()),
            });
        let pipeline_layout = ctx
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("pbr synth pipeline layout"),
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            });
        let pipeline = ctx
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("synth_pbr_texels"),
                layout: Some(&pipeline_layout),
                module: &shader,
                entry_point: Some("synth_pbr_texels"),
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

    /// Synthesize albedo, metallic-roughness, tangent normal, and AO maps on the GPU.
    ///
    /// `texels` must have length `width * height`. `ao_values`, if provided, must also have
    /// length `width * height`; otherwise `1.0` is used for every texel.
    pub fn synthesize(
        &self,
        ctx: &GpuContext,
        width: u32,
        height: u32,
        texels: &[GpuPbrTexel],
        ao_values: Option<&[f32]>,
        options: &MaterialSynthOptions,
    ) -> Result<PbrComputeOutput, GpuError> {
        if self.owner != ctx.id {
            return Err(GpuError::Invalid(
                "PBR synthesizer belongs to a different GPU context".into(),
            ));
        }
        if width == 0 || height == 0 {
            return Err(GpuError::Invalid(
                "PBR texture dimensions must be non-zero".into(),
            ));
        }
        if width > MAX_PBR_RESOLUTION || height > MAX_PBR_RESOLUTION {
            return Err(GpuError::Capacity(format!(
                "PBR resolution {width}x{height} exceeds MAX_PBR_RESOLUTION ({MAX_PBR_RESOLUTION})"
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

        let preset_u32: u32 = match options.preset {
            MaterialPreset::PaintedMetal => 0,
            MaterialPreset::BrushedMetal => 1,
            MaterialPreset::WeatheredStone => 2,
            MaterialPreset::WoodGrain => 3,
            MaterialPreset::Concrete => 4,
            MaterialPreset::ScifiPanel => 5,
        };
        let top_coat_u32: u32 = match options.top_coat {
            None => 0,
            Some(TopCoatKind::Snow) => 1,
            Some(TopCoatKind::Moss) => 2,
            Some(TopCoatKind::Dust) => 3,
            Some(TopCoatKind::RustStreaks) => 4,
        };

        let gpu_decals: Vec<GpuDecal> = options
            .decals
            .iter()
            .take(MAX_GPU_DECALS)
            .map(GpuDecal::from_spec)
            .collect();
        let decal_count = gpu_decals.len() as u32;
        let decal_upload = if gpu_decals.is_empty() {
            vec![GpuDecal::zeroed()]
        } else {
            gpu_decals
        };
        let decals_buf = ctx.init(bytemuck::cast_slice(&decal_upload), "pbr_decals");

        // Automatically tile horizontal bands so even 4096x4096 stays safely below storage limits.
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

        let world_step =
            (1.0 / (width.max(height) as f32 * options.scale.max(0.1))).clamp(1e-4, 0.02);
        let base_c = options.base_color.unwrap_or([0.0; 3]);
        let sec_c = options.secondary_color.unwrap_or([0.0; 3]);

        let mut y_offset = 0u32;
        while y_offset < height {
            let band_h = (height - y_offset).min(max_band_rows);
            let band_texels = (width as usize) * (band_h as usize);
            let start = (y_offset as usize) * (width as usize);
            let end = start + band_texels;

            let ao_slice_owned: Vec<f32>;
            let ao_slice: &[f32] = match ao_values {
                Some(v) => &v[start..end],
                None => {
                    ao_slice_owned = vec![1.0f32; band_texels];
                    &ao_slice_owned
                }
            };

            let params = GpuPbrParams {
                dims: [width, band_h, y_offset, height],
                modes: [preset_u32, options.seed, top_coat_u32, decal_count],
                material_a: [
                    options.scale.max(0.01),
                    options.wear_amount.clamp(0.0, 1.0),
                    options.grime_amount.clamp(0.0, 1.0),
                    options.bump_strength.max(0.0),
                ],
                material_b: [
                    options.roughness_bias.clamp(-0.5, 0.5),
                    options.top_coat_amount.clamp(0.0, 1.0),
                    options.top_coat_threshold.clamp(0.0, 1.0),
                    if options.base_color.is_some() {
                        1.0
                    } else {
                        0.0
                    },
                ],
                base_color_override: [
                    base_c[0],
                    base_c[1],
                    base_c[2],
                    if options.secondary_color.is_some() {
                        1.0
                    } else {
                        0.0
                    },
                ],
                secondary_color_override: [sec_c[0], sec_c[1], sec_c[2], world_step],
            };

            let out_u32_bytes = ctx.bytes(band_texels, 4)?;
            let scopes = crate::error_scopes(&ctx.device);
            let params_buf = ctx.init_uniform(bytemuck::bytes_of(&params), "pbr_params");
            let texels_buf = ctx.init(bytemuck::cast_slice(&texels[start..end]), "pbr_texels");
            let ao_in_buf = ctx.init(bytemuck::cast_slice(ao_slice), "pbr_ao_in");
            let albedo_buf = ctx.allocate(out_u32_bytes, "pbr_albedo_out");
            let mr_buf = ctx.allocate(out_u32_bytes, "pbr_mr_out");
            let normal_buf = ctx.allocate(out_u32_bytes, "pbr_normal_out");
            let ao_out_buf = ctx.allocate(out_u32_bytes, "pbr_ao_out");

            let bind_group = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("pbr synth bind group"),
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
                        resource: decals_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: albedo_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: mr_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 6,
                        resource: normal_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 7,
                        resource: ao_out_buf.as_entire_binding(),
                    },
                ],
            });
            let mut encoder = ctx.device.create_command_encoder(&Default::default());
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("synth_pbr_texels"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.dispatch_workgroups(width.div_ceil(8), band_h.div_ceil(8), 1);
            }
            ctx.queue.submit([encoder.finish()]);
            pollster::block_on(crate::finish_scopes(scopes))?;

            let raw_albedo = ctx.read(&albedo_buf, out_u32_bytes)?;
            let raw_mr = ctx.read(&mr_buf, out_u32_bytes)?;
            let raw_normal = ctx.read(&normal_buf, out_u32_bytes)?;
            let raw_ao = ctx.read(&ao_out_buf, out_u32_bytes)?;

            albedo_rgba.extend_from_slice(&raw_albedo[..band_texels * 4]);
            mr_rgba.extend_from_slice(&raw_mr[..band_texels * 4]);
            normal_rgba.extend_from_slice(&raw_normal[..band_texels * 4]);
            for chunk in raw_ao.as_chunks::<4>().0.iter().take(band_texels) {
                ao_gray.push(chunk[0]);
            }

            y_offset += band_h;
        }

        Ok(PbrComputeOutput {
            width,
            height,
            albedo_rgba,
            mr_rgba,
            normal_rgba,
            ao_gray,
        })
    }
}

/// Rasterize `mesh`'s UV0 triangles into a `width × height` buffer of world-space [`GpuPbrTexel`]s.
pub fn rasterize_mesh_uv_texels(
    mesh: &PolyMesh,
    width: u32,
    height: u32,
) -> Result<Vec<GpuPbrTexel>, GpuError> {
    if width == 0 || height == 0 || width > MAX_PBR_RESOLUTION || height > MAX_PBR_RESOLUTION {
        return Err(GpuError::Invalid(
            "invalid UV rasterization dimensions".into(),
        ));
    }
    let w = width as usize;
    let h = height as usize;
    let mut texels = vec![GpuPbrTexel::zeroed(); w * h];

    for face in mesh.faces.values() {
        if face.vertices.len() < 3 || face.corner_uvs.len() != face.vertices.len() {
            continue;
        }
        let Some(&p0) = mesh.vertices.get(&face.vertices[0]) else {
            return Err(GpuError::Invalid("face references missing vertex".into()));
        };
        let uv0 = face.corner_uvs[0];
        for i in 1..(face.vertices.len() - 1) {
            let (Some(&p1), Some(&p2)) = (
                mesh.vertices.get(&face.vertices[i]),
                mesh.vertices.get(&face.vertices[i + 1]),
            ) else {
                return Err(GpuError::Invalid("face references missing vertex".into()));
            };
            let uv1 = face.corner_uvs[i];
            let uv2 = face.corner_uvs[i + 1];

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
                            curvature: 0.0,
                            tangent,
                            handedness,
                        };
                    }
                }
            }
        }
    }

    Ok(texels)
}
