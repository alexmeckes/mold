//! Pure-WGSL GPU Block Texture Encoder (`shaders/bcn_encode.wgsl`) for BC1, BC4, and BC5.
//!
//! Dispatches `@compute @workgroup_size(8, 8, 1)` (one invocation per 4×4 block tile),
//! automatically banding 4-row-aligned horizontal strips so textures up to `4096×4096`
//! stay cleanly within storage buffer limits. Never silently falls back to CPU execution.

use crate::{BCN_ENCODE_SHADER_SOURCE, GpuContext, GpuError};
use bytemuck::{Pod, Zeroable};

/// Maximum texture dimension supported by [`GpuBcnEncoder`].
pub const MAX_BCN_GPU_RESOLUTION: u32 = 4096;

/// Uniform parameters matching `BcnParams` in `shaders/bcn_encode.wgsl` (32 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Pod, Zeroable)]
struct GpuBcnParams {
    dims: [u32; 4],
    cfg: [u32; 4],
}

/// Supported WGSL block-compression modes in [`GpuBcnEncoder`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GpuBcnMode {
    /// 8 bytes per 4×4 RGB block (`VK_FORMAT_BC1_RGB_*`).
    Bc1Rgb = 0,
    /// 8 bytes per 4×4 single-channel R block (`VK_FORMAT_BC4_UNORM_BLOCK`).
    Bc4Unorm = 1,
    /// 16 bytes per 4×4 two-channel RG block (`VK_FORMAT_BC5_UNORM_BLOCK`).
    Bc5Unorm = 2,
}

impl GpuBcnMode {
    const fn words_per_block(self) -> usize {
        match self {
            Self::Bc1Rgb | Self::Bc4Unorm => 2,
            Self::Bc5Unorm => 4,
        }
    }
}

/// GPU BC1 / BC4 / BC5 block texture encoder compute pipeline (`shaders/bcn_encode.wgsl`).
pub struct GpuBcnEncoder {
    owner: u64,
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::ComputePipeline,
}

impl GpuBcnEncoder {
    /// Compile and validate `shaders/bcn_encode.wgsl` on the configured GPU context.
    pub fn new(ctx: &GpuContext) -> Result<Self, GpuError> {
        let scopes = crate::error_scopes(&ctx.device);
        let entry = |binding: u32, ty: wgpu::BindingType| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty,
            count: None,
        };
        let layout = ctx
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("bcn encode layout"),
                entries: &[
                    entry(
                        0,
                        wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                    ),
                    entry(
                        1,
                        wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                    ),
                    entry(
                        2,
                        wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: false },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                    ),
                ],
            });
        let shader = ctx
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("bcn_encode.wgsl"),
                source: wgpu::ShaderSource::Wgsl(BCN_ENCODE_SHADER_SOURCE.into()),
            });
        let pipeline_layout = ctx
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("bcn encode pipeline layout"),
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            });
        let pipeline = ctx
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("encode_bcn_blocks"),
                layout: Some(&pipeline_layout),
                module: &shader,
                entry_point: Some("encode_bcn_blocks"),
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

    /// Encode an RGBA8 image into packed 8-byte BC1 RGB blocks on the GPU.
    pub fn encode_bc1_rgba(
        &self,
        ctx: &GpuContext,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Result<Vec<u8>, GpuError> {
        let expected = validate_dims(width, height, 4)?;
        if rgba.len() != expected {
            return Err(GpuError::Invalid(format!(
                "expected {expected} RGBA bytes for {width}x{height}, got {}",
                rgba.len()
            )));
        }
        let packed = pack_rgba_words(rgba);
        self.encode_packed(ctx, width, height, &packed, GpuBcnMode::Bc1Rgb)
    }

    /// Encode an RGB8 image into packed 8-byte BC1 RGB blocks on the GPU.
    pub fn encode_bc1_rgb(
        &self,
        ctx: &GpuContext,
        width: u32,
        height: u32,
        rgb: &[u8],
    ) -> Result<Vec<u8>, GpuError> {
        let expected = validate_dims(width, height, 3)?;
        if rgb.len() != expected {
            return Err(GpuError::Invalid(format!(
                "expected {expected} RGB bytes for {width}x{height}, got {}",
                rgb.len()
            )));
        }
        let mut packed = Vec::with_capacity((width as usize) * (height as usize));
        for px in rgb.as_chunks::<3>().0 {
            packed.push(
                u32::from(px[0])
                    | (u32::from(px[1]) << 8)
                    | (u32::from(px[2]) << 16)
                    | (255u32 << 24),
            );
        }
        self.encode_packed(ctx, width, height, &packed, GpuBcnMode::Bc1Rgb)
    }

    /// Encode a single-channel R8 grayscale image into packed 8-byte BC4 blocks on the GPU.
    pub fn encode_bc4_gray(
        &self,
        ctx: &GpuContext,
        width: u32,
        height: u32,
        gray: &[u8],
    ) -> Result<Vec<u8>, GpuError> {
        let expected = validate_dims(width, height, 1)?;
        if gray.len() != expected {
            return Err(GpuError::Invalid(format!(
                "expected {expected} R8 bytes for {width}x{height}, got {}",
                gray.len()
            )));
        }
        let packed: Vec<u32> = gray.iter().map(|&g| u32::from(g)).collect();
        self.encode_packed(ctx, width, height, &packed, GpuBcnMode::Bc4Unorm)
    }

    /// Encode a 2-channel RG8 image into packed 16-byte BC5 blocks on the GPU.
    pub fn encode_bc5_rg(
        &self,
        ctx: &GpuContext,
        width: u32,
        height: u32,
        rg: &[u8],
    ) -> Result<Vec<u8>, GpuError> {
        let expected = validate_dims(width, height, 2)?;
        if rg.len() != expected {
            return Err(GpuError::Invalid(format!(
                "expected {expected} RG8 bytes for {width}x{height}, got {}",
                rg.len()
            )));
        }
        let mut packed = Vec::with_capacity((width as usize) * (height as usize));
        for px in rg.as_chunks::<2>().0 {
            packed.push(u32::from(px[0]) | (u32::from(px[1]) << 8));
        }
        self.encode_packed(ctx, width, height, &packed, GpuBcnMode::Bc5Unorm)
    }

    /// Encode the R and G channels of an RGBA8 image into packed 16-byte BC5 blocks on the GPU.
    pub fn encode_bc5_rgba(
        &self,
        ctx: &GpuContext,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Result<Vec<u8>, GpuError> {
        let expected = validate_dims(width, height, 4)?;
        if rgba.len() != expected {
            return Err(GpuError::Invalid(format!(
                "expected {expected} RGBA bytes for {width}x{height}, got {}",
                rgba.len()
            )));
        }
        let packed = pack_rgba_words(rgba);
        self.encode_packed(ctx, width, height, &packed, GpuBcnMode::Bc5Unorm)
    }

    fn encode_packed(
        &self,
        ctx: &GpuContext,
        width: u32,
        height: u32,
        packed_rgba: &[u32],
        mode: GpuBcnMode,
    ) -> Result<Vec<u8>, GpuError> {
        if self.owner != ctx.id {
            return Err(GpuError::Invalid(
                "BCn encoder belongs to a different GPU context".into(),
            ));
        }

        let blocks_x = width.div_ceil(4);
        let blocks_y = height.div_ceil(4);
        let words_per_block = mode.words_per_block();
        let total_blocks = (blocks_x as usize) * (blocks_y as usize);
        let mut out_bytes = Vec::with_capacity(total_blocks * words_per_block * 4);

        // Band in multiples of 4 pixel rows so block rows never split across dispatches.
        let max_binding = ctx.limits().max_storage_buffer_binding_size as usize;
        let px_row_bytes = (width as usize) * 4;
        let max_band_block_rows = ((max_binding.min(64 * 1024 * 1024)) / (px_row_bytes * 4).max(1))
            .max(1)
            .min(blocks_y as usize) as u32;

        let mut by_offset = 0u32;
        while by_offset < blocks_y {
            let band_by = (blocks_y - by_offset).min(max_band_block_rows);
            let py_start = by_offset * 4;
            let band_h = (height - py_start).min(band_by * 4);
            let px_start = (py_start as usize) * (width as usize);
            let px_end = px_start + (band_h as usize) * (width as usize);
            let band_blocks = (blocks_x as usize) * (band_by as usize);
            let out_words_count = band_blocks * words_per_block;
            let out_buf_bytes = ctx.bytes(out_words_count, 4)?;

            let params = GpuBcnParams {
                dims: [width, band_h, blocks_x, band_by],
                cfg: [mode as u32, 0, 0, 0],
            };

            let scopes = crate::error_scopes(&ctx.device);
            let params_buf = ctx.init_uniform(bytemuck::bytes_of(&params), "bcn_params");
            let in_buf = ctx.init(
                bytemuck::cast_slice(&packed_rgba[px_start..px_end]),
                "bcn_pixels_in",
            );
            let out_buf = ctx.allocate(out_buf_bytes, "bcn_blocks_out");

            let bind_group = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("bcn encode bind group"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: params_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: in_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: out_buf.as_entire_binding(),
                    },
                ],
            });

            let mut encoder = ctx.device.create_command_encoder(&Default::default());
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("encode_bcn_blocks"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.dispatch_workgroups(blocks_x.div_ceil(8), band_by.div_ceil(8), 1);
            }
            ctx.queue.submit([encoder.finish()]);
            pollster::block_on(crate::finish_scopes(scopes))?;

            let raw = ctx.read(&out_buf, out_buf_bytes)?;
            out_bytes.extend_from_slice(&raw);
            by_offset += band_by;
        }

        Ok(out_bytes)
    }
}

fn validate_dims(width: u32, height: u32, channels: usize) -> Result<usize, GpuError> {
    if width == 0 || height == 0 {
        return Err(GpuError::Invalid(
            "BCn GPU texture dimensions must be non-zero".into(),
        ));
    }
    if width > MAX_BCN_GPU_RESOLUTION || height > MAX_BCN_GPU_RESOLUTION {
        return Err(GpuError::Capacity(format!(
            "BCn GPU resolution {width}x{height} exceeds MAX_BCN_GPU_RESOLUTION ({MAX_BCN_GPU_RESOLUTION})"
        )));
    }
    (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(channels))
        .ok_or_else(|| GpuError::Capacity("BCn GPU buffer length overflow".into()))
}

fn pack_rgba_words(rgba: &[u8]) -> Vec<u32> {
    let mut out = Vec::with_capacity(rgba.len() / 4);
    for px in rgba.as_chunks::<4>().0 {
        out.push(u32::from_le_bytes(*px));
    }
    out
}
