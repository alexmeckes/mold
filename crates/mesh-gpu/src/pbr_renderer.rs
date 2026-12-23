//! Hardware WGSL Cook-Torrance GGX PBR Offscreen Preview Renderer (`shaders/pbr_preview.wgsl`).
//!
//! Features:
//! - Metallic-roughness Cook-Torrance GGX BRDF
//! - Tangent-space normal map support (graceful geometric-normal fallback when unbound)
//! - Directional 3×3 hardware PCF shadow map pass
//! - Z-up hemisphere IBL + ambient occlusion term
//! - ACES filmic tone-mapping + sRGB output
//! - Deterministic offscreen RGBA8 readback and pure-Rust PNG encoding
//!
//! Strictly **zero silent GPU→CPU fallback**: if no hardware adapter is available or pipeline
//! setup fails, callers receive an explicit [`GpuError`].

use crate::{GpuContext, GpuError, PBR_PREVIEW_SHADER_SOURCE};
use bytemuck::{Pod, Zeroable};
use mesh_model::{FaceShading, PolyMesh, VertexId, face_triangles};
use std::collections::BTreeMap;
use std::sync::mpsc;

/// Minimum supported offscreen render resolution.
pub const MIN_PBR_PREVIEW_SIZE: u32 = 32;
/// Maximum supported offscreen render resolution.
pub const MAX_PBR_PREVIEW_SIZE: u32 = 2048;
/// Default directional shadow map resolution (square).
pub const DEFAULT_SHADOW_MAP_SIZE: u32 = 1024;

/// Packed 64-byte vertex matching `VertexIn` in `shaders/pbr_preview.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
struct PbrVertex {
    position: [f32; 3],
    normal: [f32; 3],
    tangent: [f32; 4],
    uv: [f32; 2],
    color: [f32; 4],
}

/// Uniform block matching `PbrUniforms` in `shaders/pbr_preview.wgsl` (256 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
struct PbrUniforms {
    view_proj: [[f32; 4]; 4],
    light_view_proj: [[f32; 4]; 4],
    camera_pos: [f32; 4],
    light_dir: [f32; 4],
    light_color: [f32; 4],
    sky_color: [f32; 4],
    ground_color: [f32; 4],
    material_factors: [f32; 4],
    pbr_params: [f32; 4],
    texture_flags: [f32; 4],
}

/// Tightly packed RGBA8 2D texture uploaded to the GPU PBR pipeline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GpuTexture2d {
    pub width: u32,
    pub height: u32,
    /// `width * height * 4` RGBA8 bytes.
    pub rgba: Vec<u8>,
}

impl GpuTexture2d {
    /// Validate dimensions and byte count against `width * height * 4`.
    pub fn validate(&self, label: &str) -> Result<(), GpuError> {
        if self.width == 0 || self.height == 0 {
            return Err(GpuError::Invalid(format!(
                "{label} texture dimensions must be non-zero"
            )));
        }
        let expected = (self.width as usize)
            .checked_mul(self.height as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| GpuError::Capacity(format!("{label} texture dimensions overflow")))?;
        if self.rgba.len() != expected {
            return Err(GpuError::Invalid(format!(
                "{label} texture length {} != expected {expected} ({}x{} RGBA8)",
                self.rgba.len(),
                self.width,
                self.height
            )));
        }
        Ok(())
    }
}

/// Per-material-slot PBR parameters and optional 2D RGBA8 maps.
#[derive(Clone, Debug, PartialEq)]
pub struct GpuPbrMaterial {
    /// Linear base color `[r, g, b, a]` in `[0.0, 1.0]`.
    pub base_color: [f32; 4],
    /// Metallic factor in `[0.0, 1.0]`.
    pub metallic: f32,
    /// Perceptual roughness factor in `[0.04, 1.0]`.
    pub roughness: f32,
    /// Tangent-space normal map scale (default `1.0`).
    pub normal_scale: f32,
    /// Optional sRGB RGBA8 albedo texture.
    pub albedo_map: Option<GpuTexture2d>,
    /// Optional tangent-space normal RGBA8 texture (`None` falls back cleanly to geometric normal).
    pub normal_map: Option<GpuTexture2d>,
    /// Optional glTF metallic-roughness RGBA8 texture (`G = roughness`, `B = metallic`).
    pub metallic_roughness_map: Option<GpuTexture2d>,
    /// Optional ambient occlusion RGBA8 texture (`R = AO`).
    pub ao_map: Option<GpuTexture2d>,
}

impl Default for GpuPbrMaterial {
    fn default() -> Self {
        Self {
            base_color: [0.72, 0.72, 0.74, 1.0],
            metallic: 0.05,
            roughness: 0.55,
            normal_scale: 1.0,
            albedo_map: None,
            normal_map: None,
            metallic_roughness_map: None,
            ao_map: None,
        }
    }
}

/// Explicit perspective camera parameters for [`GpuPbrRenderer::render`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GpuPbrCamera {
    pub eye: [f32; 3],
    pub target: [f32; 3],
    pub up: [f32; 3],
    pub fov_y_deg: f32,
}

impl GpuPbrCamera {
    /// Compute an auto-framed Z-up perspective camera enclosing `(bounds_min, bounds_max)`.
    pub fn auto_frame(
        bounds_min: [f32; 3],
        bounds_max: [f32; 3],
        azimuth_deg: f32,
        elevation_deg: f32,
        fov_y_deg: f32,
    ) -> Self {
        let center = [
            0.5 * (bounds_min[0] + bounds_max[0]),
            0.5 * (bounds_min[1] + bounds_max[1]),
            0.5 * (bounds_min[2] + bounds_max[2]),
        ];
        let ext = [
            (bounds_max[0] - bounds_min[0]).max(1e-4),
            (bounds_max[1] - bounds_min[1]).max(1e-4),
            (bounds_max[2] - bounds_min[2]).max(1e-4),
        ];
        let radius = 0.5 * (ext[0] * ext[0] + ext[1] * ext[1] + ext[2] * ext[2]).sqrt();
        let half_fov = (fov_y_deg.clamp(10.0, 120.0) * 0.5).to_radians();
        let distance = (radius / half_fov.sin().max(0.1)) * 1.25;

        let az = azimuth_deg.to_radians();
        let el = elevation_deg.clamp(-85.0, 85.0).to_radians();
        let cos_el = el.cos();
        let dir = [az.sin() * cos_el, -az.cos() * cos_el, el.sin()];
        let eye = [
            center[0] + dir[0] * distance,
            center[1] + dir[1] * distance,
            center[2] + dir[2] * distance,
        ];
        Self {
            eye,
            target: center,
            up: [0.0, 0.0, 1.0],
            fov_y_deg: fov_y_deg.clamp(10.0, 120.0),
        }
    }
}

/// Configuration for [`GpuPbrRenderer::render`].
#[derive(Clone, Debug, PartialEq)]
pub struct GpuPbrOptions {
    pub width: u32,
    pub height: u32,
    pub shadow_map_size: u32,
    pub camera: Option<GpuPbrCamera>,
    pub azimuth_deg: f32,
    pub elevation_deg: f32,
    pub fov_y_deg: f32,
    /// Direction pointing *toward* the directional key light.
    pub light_dir: [f32; 3],
    /// Linear key light RGB radiance.
    pub light_color: [f32; 3],
    pub light_intensity: f32,
    /// Upper hemisphere IBL sky radiance.
    pub sky_color: [f32; 3],
    /// Lower hemisphere IBL ground bounce radiance.
    pub ground_color: [f32; 3],
    pub ibl_strength: f32,
    pub ao_strength: f32,
    pub exposure: f32,
    pub shadow_bias: f32,
    pub shadows_enabled: bool,
    /// Clear RGBA background color (`[r, g, b, a]` in `[0.0, 1.0]`).
    pub background: [f32; 4],
    /// Per-material-slot overrides keyed by `PolyFace::material`.
    pub materials: BTreeMap<u32, GpuPbrMaterial>,
    /// Fallback material for slots not present in `materials`.
    pub default_material: GpuPbrMaterial,
}

impl Default for GpuPbrOptions {
    fn default() -> Self {
        Self {
            width: 384,
            height: 384,
            shadow_map_size: DEFAULT_SHADOW_MAP_SIZE,
            camera: None,
            azimuth_deg: 36.0,
            elevation_deg: 24.0,
            fov_y_deg: 35.0,
            light_dir: [0.55, -0.65, 0.85],
            light_color: [1.0, 0.97, 0.92],
            light_intensity: 3.0,
            sky_color: [0.58, 0.68, 0.84],
            ground_color: [0.22, 0.20, 0.18],
            ibl_strength: 0.75,
            ao_strength: 1.0,
            exposure: 1.05,
            shadow_bias: 0.0025,
            shadows_enabled: true,
            background: [0.14, 0.15, 0.18, 1.0],
            materials: BTreeMap::new(),
            default_material: GpuPbrMaterial::default(),
        }
    }
}

/// Deterministic RGBA8 + PNG offscreen render output from [`GpuPbrRenderer::render`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GpuPbrOutput {
    pub width: u32,
    pub height: u32,
    /// Tightly packed `width * height * 4` RGBA8 pixels (row-major, top-to-bottom).
    pub rgba: Vec<u8>,
    /// Standards-compliant RGBA8 PNG bytes encoded from `rgba`.
    pub png_bytes: Vec<u8>,
    pub triangle_count: usize,
    pub vertex_count: usize,
    pub adapter_name: String,
    pub shadows_enabled: bool,
}

/// Hardware WGSL PBR renderer bound to a [`GpuContext`].
///
/// Compiles both the directional depth shadow pipeline and Cook-Torrance GGX PBR pipeline once
/// upon construction. Never silently falls back to CPU rasterization.
pub struct GpuPbrRenderer {
    owner: u64,
    bind_group_layout: wgpu::BindGroupLayout,
    shadow_pipeline: wgpu::RenderPipeline,
    pbr_pipeline: wgpu::RenderPipeline,
    mat_sampler: wgpu::Sampler,
    shadow_sampler: wgpu::Sampler,
    white_view: wgpu::TextureView,
    flat_normal_view: wgpu::TextureView,
}

impl GpuPbrRenderer {
    /// Compile and validate `shaders/pbr_preview.wgsl` pipelines on `ctx`.
    pub fn new(ctx: &GpuContext) -> Result<Self, GpuError> {
        let scopes = crate::error_scopes(&ctx.device);

        let bind_group_layout =
            ctx.device
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("pbr preview bind group layout"),
                    entries: &[
                        wgpu::BindGroupLayoutEntry {
                            binding: 0,
                            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                            ty: wgpu::BindingType::Buffer {
                                ty: wgpu::BufferBindingType::Uniform,
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 1,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Texture {
                                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                                view_dimension: wgpu::TextureViewDimension::D2,
                                multisampled: false,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 2,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Texture {
                                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                                view_dimension: wgpu::TextureViewDimension::D2,
                                multisampled: false,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 3,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Texture {
                                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                                view_dimension: wgpu::TextureViewDimension::D2,
                                multisampled: false,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 4,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Texture {
                                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                                view_dimension: wgpu::TextureViewDimension::D2,
                                multisampled: false,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 5,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 6,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Texture {
                                sample_type: wgpu::TextureSampleType::Depth,
                                view_dimension: wgpu::TextureViewDimension::D2,
                                multisampled: false,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 7,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                            count: None,
                        },
                    ],
                });

        let shader = ctx
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("pbr_preview.wgsl"),
                source: wgpu::ShaderSource::Wgsl(PBR_PREVIEW_SHADER_SOURCE.into()),
            });

        let pipeline_layout = ctx
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("pbr preview pipeline layout"),
                bind_group_layouts: &[Some(&bind_group_layout)],
                immediate_size: 0,
            });

        let vertex_attrs = [
            wgpu::VertexAttribute {
                offset: 0,
                shader_location: 0,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: 12,
                shader_location: 1,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: 24,
                shader_location: 2,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: 40,
                shader_location: 3,
                format: wgpu::VertexFormat::Float32x2,
            },
            wgpu::VertexAttribute {
                offset: 48,
                shader_location: 4,
                format: wgpu::VertexFormat::Float32x4,
            },
        ];

        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<PbrVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &vertex_attrs,
        };

        let shadow_pipeline = ctx
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("pbr directional shadow pipeline"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_shadow"),
                    buffers: &[Some(vertex_layout.clone())],
                    compilation_options: Default::default(),
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    unclipped_depth: false,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    conservative: false,
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState {
                        constant: 2,
                        slope_scale: 1.5,
                        clamp: 0.0,
                    },
                }),
                multisample: wgpu::MultisampleState::default(),
                fragment: None,
                multiview_mask: None,
                cache: None,
            });

        let pbr_pipeline = ctx
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("pbr cook-torrance ggx pipeline"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_pbr"),
                    buffers: &[Some(vertex_layout)],
                    compilation_options: Default::default(),
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    unclipped_depth: false,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    conservative: false,
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_pbr"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                multiview_mask: None,
                cache: None,
            });

        let mat_sampler = ctx.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("pbr material linear sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });

        let shadow_sampler = ctx.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("pbr shadow pcf sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });

        let white_view = upload_rgba_texture(
            ctx,
            &GpuTexture2d {
                width: 1,
                height: 1,
                rgba: vec![255, 255, 255, 255],
            },
            "pbr fallback white",
        )?;
        let flat_normal_view = upload_rgba_texture(
            ctx,
            &GpuTexture2d {
                width: 1,
                height: 1,
                rgba: vec![128, 128, 255, 255],
            },
            "pbr fallback flat normal",
        )?;

        pollster::block_on(crate::finish_scopes(scopes))?;

        Ok(Self {
            owner: ctx.id,
            bind_group_layout,
            shadow_pipeline,
            pbr_pipeline,
            mat_sampler,
            shadow_sampler,
            white_view,
            flat_normal_view,
        })
    }

    /// Render `mesh` on the hardware GPU into an offscreen RGBA8 target and read back both
    /// tightly packed RGBA8 pixels and standards-compliant PNG bytes.
    pub fn render(
        &self,
        ctx: &GpuContext,
        mesh: &PolyMesh,
        options: &GpuPbrOptions,
    ) -> Result<GpuPbrOutput, GpuError> {
        if ctx.id != self.owner {
            return Err(GpuError::Invalid(
                "GpuPbrRenderer belongs to a different GpuContext".into(),
            ));
        }
        if options.width < MIN_PBR_PREVIEW_SIZE
            || options.width > MAX_PBR_PREVIEW_SIZE
            || options.height < MIN_PBR_PREVIEW_SIZE
            || options.height > MAX_PBR_PREVIEW_SIZE
        {
            return Err(GpuError::Invalid(format!(
                "render dimensions {}x{} outside supported {MIN_PBR_PREVIEW_SIZE}..={MAX_PBR_PREVIEW_SIZE}",
                options.width, options.height
            )));
        }
        let shadow_size = options.shadow_map_size.clamp(64, 2048);

        let (batches, bounds_min, bounds_max, total_tris) = build_pbr_batches(mesh)?;
        if total_tris == 0 {
            return Err(GpuError::Invalid(
                "cannot render an empty PolyMesh with zero triangles".into(),
            ));
        }

        let camera = options.camera.unwrap_or_else(|| {
            GpuPbrCamera::auto_frame(
                bounds_min,
                bounds_max,
                options.azimuth_deg,
                options.elevation_deg,
                options.fov_y_deg,
            )
        });
        let aspect = options.width as f32 / options.height as f32;
        let center = [
            0.5 * (bounds_min[0] + bounds_max[0]),
            0.5 * (bounds_min[1] + bounds_max[1]),
            0.5 * (bounds_min[2] + bounds_max[2]),
        ];
        let ext = [
            (bounds_max[0] - bounds_min[0]).max(1e-4),
            (bounds_max[1] - bounds_min[1]).max(1e-4),
            (bounds_max[2] - bounds_min[2]).max(1e-4),
        ];
        let radius = 0.5 * (ext[0] * ext[0] + ext[1] * ext[1] + ext[2] * ext[2]).sqrt();
        let cam_dist = vec3_len(vec3_sub(camera.eye, center)).max(radius * 0.5);
        let near = (cam_dist - radius * 2.5).max(0.01).min(cam_dist * 0.25);
        let far = (cam_dist + radius * 4.0).max(near + 10.0);

        let view = mat4_look_at_rh(camera.eye, camera.target, camera.up);
        let proj = mat4_perspective_rh_zo(camera.fov_y_deg.to_radians(), aspect, near, far);
        let view_proj = mat4_mul(proj, view);

        let light_dir = vec3_normalize(options.light_dir).unwrap_or([
            0.5,
            -0.5,
            std::f32::consts::FRAC_1_SQRT_2,
        ]);
        let light_dist = (radius * 3.0).max(2.0);
        let light_eye = [
            center[0] + light_dir[0] * light_dist,
            center[1] + light_dir[1] * light_dist,
            center[2] + light_dir[2] * light_dist,
        ];
        let light_up = if light_dir[2].abs() > 0.95 {
            [0.0, 1.0, 0.0]
        } else {
            [0.0, 0.0, 1.0]
        };
        let light_view = mat4_look_at_rh(light_eye, center, light_up);
        let ortho_extent = (radius * 1.45).max(0.25);
        let light_proj = mat4_ortho_rh_zo(
            -ortho_extent,
            ortho_extent,
            -ortho_extent,
            ortho_extent,
            0.05,
            light_dist + radius * 3.0,
        );
        let light_view_proj = mat4_mul(light_proj, light_view);

        let scopes = crate::error_scopes(&ctx.device);

        // Flatten all material batches into one vertex buffer with explicit per-slot draw ranges.
        let mut all_verts = Vec::with_capacity(total_tris * 3);
        let mut draw_ranges: Vec<(u32, std::ops::Range<u32>)> = Vec::with_capacity(batches.len());
        for (slot, verts) in batches {
            let start = all_verts.len() as u32;
            all_verts.extend_from_slice(&verts);
            let end = all_verts.len() as u32;
            draw_ranges.push((slot, start..end));
        }

        let vertex_bytes = bytemuck::cast_slice(&all_verts);
        let vertex_buffer = ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("pbr preview vertices"),
            size: (vertex_bytes.len() as u64).max(64),
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        ctx.queue.write_buffer(&vertex_buffer, 0, vertex_bytes);

        // Offscreen render targets: shadow depth map, color RGBA8, main depth buffer.
        let shadow_tex = ctx.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("pbr directional shadow map"),
            size: wgpu::Extent3d {
                width: shadow_size,
                height: shadow_size,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let shadow_view = shadow_tex.create_view(&Default::default());

        let color_tex = ctx.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("pbr offscreen color"),
            size: wgpu::Extent3d {
                width: options.width,
                height: options.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let color_view = color_tex.create_view(&Default::default());

        let depth_tex = ctx.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("pbr offscreen depth"),
            size: wgpu::Extent3d {
                width: options.width,
                height: options.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let depth_view = depth_tex.create_view(&Default::default());

        // Prepare per-slot bind groups + uniform buffers.
        struct SlotBinding {
            bind_group: wgpu::BindGroup,
            range: std::ops::Range<u32>,
        }
        let mut slot_bindings = Vec::with_capacity(draw_ranges.len());
        let mut shadow_bind_group: Option<wgpu::BindGroup> = None;

        for (slot, range) in draw_ranges {
            let mat = options
                .materials
                .get(&slot)
                .unwrap_or(&options.default_material);
            let albedo_view_owned = match &mat.albedo_map {
                Some(tex) => Some(upload_rgba_texture(ctx, tex, "pbr albedo")?),
                None => None,
            };
            let normal_view_owned = match &mat.normal_map {
                Some(tex) => Some(upload_rgba_texture(ctx, tex, "pbr normal")?),
                None => None,
            };
            let mr_view_owned = match &mat.metallic_roughness_map {
                Some(tex) => Some(upload_rgba_texture(ctx, tex, "pbr metallic_roughness")?),
                None => None,
            };
            let ao_view_owned = match &mat.ao_map {
                Some(tex) => Some(upload_rgba_texture(ctx, tex, "pbr ao")?),
                None => None,
            };

            let uniforms = PbrUniforms {
                view_proj,
                light_view_proj,
                camera_pos: [
                    camera.eye[0],
                    camera.eye[1],
                    camera.eye[2],
                    mat.normal_scale,
                ],
                light_dir: [
                    light_dir[0],
                    light_dir[1],
                    light_dir[2],
                    options.light_intensity.max(0.0),
                ],
                light_color: [
                    options.light_color[0],
                    options.light_color[1],
                    options.light_color[2],
                    options.shadow_bias.max(1e-5),
                ],
                sky_color: [
                    options.sky_color[0],
                    options.sky_color[1],
                    options.sky_color[2],
                    options.ibl_strength.max(0.0),
                ],
                ground_color: [
                    options.ground_color[0],
                    options.ground_color[1],
                    options.ground_color[2],
                    options.ao_strength.clamp(0.0, 1.0),
                ],
                material_factors: [
                    mat.base_color[0].clamp(0.0, 1.0),
                    mat.base_color[1].clamp(0.0, 1.0),
                    mat.base_color[2].clamp(0.0, 1.0),
                    options.exposure.max(0.05),
                ],
                pbr_params: [
                    mat.metallic.clamp(0.0, 1.0),
                    mat.roughness.clamp(0.04, 1.0),
                    if normal_view_owned.is_some() {
                        1.0
                    } else {
                        0.0
                    },
                    if options.shadows_enabled { 1.0 } else { 0.0 },
                ],
                texture_flags: [
                    if albedo_view_owned.is_some() {
                        1.0
                    } else {
                        0.0
                    },
                    if mr_view_owned.is_some() { 1.0 } else { 0.0 },
                    if ao_view_owned.is_some() { 1.0 } else { 0.0 },
                    shadow_size as f32,
                ],
            };
            let uniform_buf = ctx.init_uniform(bytemuck::bytes_of(&uniforms), "pbr uniforms");

            if shadow_bind_group.is_none() {
                // Dedicated shadow-pass bind group (binds dummy depth view not used by vs_shadow,
                // avoiding simultaneous depth-attachment + sampled-texture usage conflict).
                let dummy_depth = ctx.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("pbr shadow dummy depth"),
                    size: wgpu::Extent3d {
                        width: 1,
                        height: 1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Depth32Float,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                });
                let dummy_depth_view = dummy_depth.create_view(&Default::default());
                shadow_bind_group =
                    Some(ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("pbr shadow bind group"),
                        layout: &self.bind_group_layout,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: uniform_buf.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::TextureView(&self.white_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: wgpu::BindingResource::TextureView(
                                    &self.flat_normal_view,
                                ),
                            },
                            wgpu::BindGroupEntry {
                                binding: 3,
                                resource: wgpu::BindingResource::TextureView(&self.white_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 4,
                                resource: wgpu::BindingResource::TextureView(&self.white_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 5,
                                resource: wgpu::BindingResource::Sampler(&self.mat_sampler),
                            },
                            wgpu::BindGroupEntry {
                                binding: 6,
                                resource: wgpu::BindingResource::TextureView(&dummy_depth_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 7,
                                resource: wgpu::BindingResource::Sampler(&self.shadow_sampler),
                            },
                        ],
                    }));
            }

            let bind_group = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("pbr slot bind group"),
                layout: &self.bind_group_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: uniform_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(
                            albedo_view_owned.as_ref().unwrap_or(&self.white_view),
                        ),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(
                            normal_view_owned.as_ref().unwrap_or(&self.flat_normal_view),
                        ),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(
                            mr_view_owned.as_ref().unwrap_or(&self.white_view),
                        ),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::TextureView(
                            ao_view_owned.as_ref().unwrap_or(&self.white_view),
                        ),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: wgpu::BindingResource::Sampler(&self.mat_sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 6,
                        resource: wgpu::BindingResource::TextureView(&shadow_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 7,
                        resource: wgpu::BindingResource::Sampler(&self.shadow_sampler),
                    },
                ],
            });
            slot_bindings.push(SlotBinding { bind_group, range });
        }

        // Encode Pass 1 (directional shadow map) + Pass 2 (Cook-Torrance GGX PBR) + readback copy.
        let unpadded_bpr = options.width * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_bpr = unpadded_bpr.div_ceil(align) * align;
        let readback_size = u64::from(padded_bpr) * u64::from(options.height);
        let staging = ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("pbr offscreen readback"),
            size: readback_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder = ctx.device.create_command_encoder(&Default::default());

        // Pass 1: directional shadow depth pass (always clear to 1.0 so sampled depth is defined).
        {
            let mut shadow_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("pbr shadow depth pass"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &shadow_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if options.shadows_enabled
                && let Some(ref sbg) = shadow_bind_group
            {
                shadow_pass.set_pipeline(&self.shadow_pipeline);
                shadow_pass.set_bind_group(0, sbg, &[]);
                shadow_pass.set_vertex_buffer(0, vertex_buffer.slice(..));
                shadow_pass.draw(0..all_verts.len() as u32, 0..1);
            }
        }

        // Pass 2: Cook-Torrance GGX PBR main pass.
        {
            let mut pbr_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("pbr shaded pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &color_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: f64::from(options.background[0]),
                            g: f64::from(options.background[1]),
                            b: f64::from(options.background[2]),
                            a: f64::from(options.background[3]),
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pbr_pass.set_pipeline(&self.pbr_pipeline);
            pbr_pass.set_vertex_buffer(0, vertex_buffer.slice(..));
            for slot in &slot_bindings {
                pbr_pass.set_bind_group(0, &slot.bind_group, &[]);
                pbr_pass.draw(slot.range.clone(), 0..1);
            }
        }

        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &color_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bpr),
                    rows_per_image: Some(options.height),
                },
            },
            wgpu::Extent3d {
                width: options.width,
                height: options.height,
                depth_or_array_layers: 1,
            },
        );

        ctx.queue.submit([encoder.finish()]);
        pollster::block_on(crate::finish_scopes(scopes))?;

        let (tx, rx) = mpsc::channel();
        staging.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        ctx.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| GpuError::Device(e.to_string()))?;
        rx.recv()
            .map_err(|e| GpuError::Device(e.to_string()))?
            .map_err(|e| GpuError::Device(e.to_string()))?;

        let mapped = staging
            .slice(..)
            .get_mapped_range()
            .map_err(|e| GpuError::Device(e.to_string()))?;

        let row_bytes = unpadded_bpr as usize;
        let stride = padded_bpr as usize;
        let mut rgba = Vec::with_capacity(row_bytes * options.height as usize);
        for y in 0..options.height as usize {
            let start = y * stride;
            rgba.extend_from_slice(&mapped[start..start + row_bytes]);
        }
        drop(mapped);
        staging.unmap();

        let png_bytes = encode_rgba_png_uncompressed(options.width, options.height, &rgba)?;

        Ok(GpuPbrOutput {
            width: options.width,
            height: options.height,
            rgba,
            png_bytes,
            triangle_count: total_tris,
            vertex_count: all_verts.len(),
            adapter_name: ctx.adapter_info().name.clone(),
            shadows_enabled: options.shadows_enabled,
        })
    }
}

fn upload_rgba_texture(
    ctx: &GpuContext,
    tex: &GpuTexture2d,
    label: &str,
) -> Result<wgpu::TextureView, GpuError> {
    tex.validate(label)?;
    let gpu_tex = ctx.device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: tex.width,
            height: tex.height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    ctx.queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &gpu_tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &tex.rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(tex.width * 4),
            rows_per_image: Some(tex.height),
        },
        wgpu::Extent3d {
            width: tex.width,
            height: tex.height,
            depth_or_array_layers: 1,
        },
    );
    Ok(gpu_tex.create_view(&Default::default()))
}

type PbrBatchesResult = (BTreeMap<u32, Vec<PbrVertex>>, [f32; 3], [f32; 3], usize);

fn build_pbr_batches(mesh: &PolyMesh) -> Result<PbrBatchesResult, GpuError> {
    if mesh.vertices.is_empty() || mesh.faces.is_empty() {
        return Err(GpuError::Invalid("mesh has no vertices or faces".into()));
    }

    // Compute deterministic vertex-averaged smooth normals for smooth-shaded faces.
    let mut smooth_accum: BTreeMap<VertexId, [f64; 3]> = BTreeMap::new();
    for face in mesh.faces.values() {
        let tris = face_triangles(mesh, face).map_err(GpuError::Model)?;
        for tri in tris {
            let v0 = face.vertices[tri[0]];
            let v1 = face.vertices[tri[1]];
            let v2 = face.vertices[tri[2]];
            let p0 = mesh.vertices[&v0];
            let p1 = mesh.vertices[&v1];
            let p2 = mesh.vertices[&v2];
            let n = tri_area_normal_f64(p0, p1, p2);
            for vid in [v0, v1, v2] {
                let acc = smooth_accum.entry(vid).or_insert([0.0; 3]);
                acc[0] += n[0];
                acc[1] += n[1];
                acc[2] += n[2];
            }
        }
    }
    let smooth_normals: BTreeMap<VertexId, [f32; 3]> = smooth_accum
        .into_iter()
        .map(|(vid, acc)| {
            let len = (acc[0] * acc[0] + acc[1] * acc[1] + acc[2] * acc[2]).sqrt();
            let n = if len > 1e-12 {
                [
                    (acc[0] / len) as f32,
                    (acc[1] / len) as f32,
                    (acc[2] / len) as f32,
                ]
            } else {
                [0.0, 0.0, 1.0]
            };
            (vid, n)
        })
        .collect();

    let mut bmin = [f32::INFINITY; 3];
    let mut bmax = [f32::NEG_INFINITY; 3];
    let mut batches: BTreeMap<u32, Vec<PbrVertex>> = BTreeMap::new();
    let mut total_tris = 0usize;

    for face in mesh.faces.values() {
        let tris = face_triangles(mesh, face).map_err(GpuError::Model)?;
        let slot_verts = batches.entry(face.material).or_default();
        let is_smooth = face.shading == FaceShading::Smooth;

        for tri in tris {
            let vids = [
                face.vertices[tri[0]],
                face.vertices[tri[1]],
                face.vertices[tri[2]],
            ];
            let pos = vids.map(|v| mesh.vertices[&v]);
            let uvs = [
                face.corner_uvs.get(tri[0]).copied().unwrap_or([0.0, 0.0]),
                face.corner_uvs.get(tri[1]).copied().unwrap_or([0.0, 0.0]),
                face.corner_uvs.get(tri[2]).copied().unwrap_or([0.0, 0.0]),
            ];
            let flat_n = vec3_normalize(vec3_cross(
                vec3_sub(pos[1], pos[0]),
                vec3_sub(pos[2], pos[0]),
            ))
            .unwrap_or([0.0, 0.0, 1.0]);

            let normals = if is_smooth {
                vids.map(|v| smooth_normals.get(&v).copied().unwrap_or(flat_n))
            } else {
                [flat_n; 3]
            };

            let tangent = compute_triangle_tangent(pos, uvs, flat_n);

            for i in 0..3 {
                for k in 0..3 {
                    bmin[k] = bmin[k].min(pos[i][k]);
                    bmax[k] = bmax[k].max(pos[i][k]);
                }
                slot_verts.push(PbrVertex {
                    position: pos[i],
                    normal: normals[i],
                    tangent,
                    uv: uvs[i],
                    color: [1.0, 1.0, 1.0, 1.0],
                });
            }
            total_tris += 1;
        }
    }

    Ok((batches, bmin, bmax, total_tris))
}

fn compute_triangle_tangent(pos: [[f32; 3]; 3], uvs: [[f32; 2]; 3], normal: [f32; 3]) -> [f32; 4] {
    let e1 = vec3_sub(pos[1], pos[0]);
    let e2 = vec3_sub(pos[2], pos[0]);
    let du1 = uvs[1][0] - uvs[0][0];
    let dv1 = uvs[1][1] - uvs[0][1];
    let du2 = uvs[2][0] - uvs[0][0];
    let dv2 = uvs[2][1] - uvs[0][1];
    let det = du1 * dv2 - du2 * dv1;

    if det.abs() > 1e-8 {
        let inv = 1.0 / det;
        let t = [
            inv * (dv2 * e1[0] - dv1 * e2[0]),
            inv * (dv2 * e1[1] - dv1 * e2[1]),
            inv * (dv2 * e1[2] - dv1 * e2[2]),
        ];
        let b = [
            inv * (-du2 * e1[0] + du1 * e2[0]),
            inv * (-du2 * e1[1] + du1 * e2[1]),
            inv * (-du2 * e1[2] + du1 * e2[2]),
        ];
        let t_dot_n = vec3_dot(t, normal);
        let t_ortho = [
            t[0] - normal[0] * t_dot_n,
            t[1] - normal[1] * t_dot_n,
            t[2] - normal[2] * t_dot_n,
        ];
        if let Some(unit_t) = vec3_normalize(t_ortho) {
            let handed = if vec3_dot(vec3_cross(normal, unit_t), b) < 0.0 {
                -1.0
            } else {
                1.0
            };
            return [unit_t[0], unit_t[1], unit_t[2], handed];
        }
    }

    // Orthonormal fallback tangent frame when UVs are degenerate.
    let axis = if normal[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let t = vec3_normalize(vec3_cross(axis, normal)).unwrap_or([1.0, 0.0, 0.0]);
    [t[0], t[1], t[2], 1.0]
}

fn tri_area_normal_f64(p0: [f32; 3], p1: [f32; 3], p2: [f32; 3]) -> [f64; 3] {
    let e1 = [
        f64::from(p1[0]) - f64::from(p0[0]),
        f64::from(p1[1]) - f64::from(p0[1]),
        f64::from(p1[2]) - f64::from(p0[2]),
    ];
    let e2 = [
        f64::from(p2[0]) - f64::from(p0[0]),
        f64::from(p2[1]) - f64::from(p0[1]),
        f64::from(p2[2]) - f64::from(p0[2]),
    ];
    [
        e1[1] * e2[2] - e1[2] * e2[1],
        e1[2] * e2[0] - e1[0] * e2[2],
        e1[0] * e2[1] - e1[1] * e2[0],
    ]
}

#[inline]
fn vec3_sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn vec3_dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn vec3_cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[inline]
fn vec3_len(v: [f32; 3]) -> f32 {
    vec3_dot(v, v).sqrt()
}

#[inline]
fn vec3_normalize(v: [f32; 3]) -> Option<[f32; 3]> {
    let len = vec3_len(v);
    if len.is_finite() && len > 1e-8 {
        Some([v[0] / len, v[1] / len, v[2] / len])
    } else {
        None
    }
}

/// Column-major right-handed LookAt matrix (`M * p` maps world -> view space with `-Z` forward).
fn mat4_look_at_rh(eye: [f32; 3], target: [f32; 3], up: [f32; 3]) -> [[f32; 4]; 4] {
    let f = vec3_normalize(vec3_sub(target, eye)).unwrap_or([0.0, 1.0, 0.0]);
    let up_ref = if vec3_dot(f, up).abs() > 0.99 {
        [0.0, 1.0, 0.0]
    } else {
        up
    };
    let s = vec3_normalize(vec3_cross(f, up_ref)).unwrap_or([1.0, 0.0, 0.0]);
    let u = vec3_cross(s, f);
    [
        [s[0], u[0], -f[0], 0.0],
        [s[1], u[1], -f[1], 0.0],
        [s[2], u[2], -f[2], 0.0],
        [-vec3_dot(s, eye), -vec3_dot(u, eye), vec3_dot(f, eye), 1.0],
    ]
}

/// Column-major right-handed WebGPU perspective projection (`z_ndc ∈ [0, 1]`).
fn mat4_perspective_rh_zo(fov_y_rad: f32, aspect: f32, near: f32, far: f32) -> [[f32; 4]; 4] {
    let f = 1.0 / (fov_y_rad * 0.5).tan().max(1e-5);
    let nf = 1.0 / (near - far);
    [
        [f / aspect.max(1e-4), 0.0, 0.0, 0.0],
        [0.0, f, 0.0, 0.0],
        [0.0, 0.0, far * nf, -1.0],
        [0.0, 0.0, far * near * nf, 0.0],
    ]
}

/// Column-major right-handed WebGPU orthographic projection (`z_ndc ∈ [0, 1]`).
fn mat4_ortho_rh_zo(
    left: f32,
    right: f32,
    bottom: f32,
    top: f32,
    near: f32,
    far: f32,
) -> [[f32; 4]; 4] {
    let rl = 1.0 / (right - left);
    let tb = 1.0 / (top - bottom);
    let fn_inv = 1.0 / (near - far);
    [
        [2.0 * rl, 0.0, 0.0, 0.0],
        [0.0, 2.0 * tb, 0.0, 0.0],
        [0.0, 0.0, fn_inv, 0.0],
        [
            -(right + left) * rl,
            -(top + bottom) * tb,
            near * fn_inv,
            1.0,
        ],
    ]
}

fn mat4_mul(a: [[f32; 4]; 4], b: [[f32; 4]; 4]) -> [[f32; 4]; 4] {
    let mut out = [[0.0f32; 4]; 4];
    for col in 0..4 {
        for row in 0..4 {
            out[col][row] = a[0][row] * b[col][0]
                + a[1][row] * b[col][1]
                + a[2][row] * b[col][2]
                + a[3][row] * b[col][3];
        }
    }
    out
}

// -----------------------------------------------------------------------------
// Zero-dependency deterministic RFC-1950 / ISO-15948 RGBA8 PNG encoder
// -----------------------------------------------------------------------------

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn adler32(bytes: &[u8]) -> u32 {
    const MOD: u32 = 65521;
    let mut s1 = 1u32;
    let mut s2 = 0u32;
    for &b in bytes {
        s1 = (s1 + u32::from(b)) % MOD;
        s2 = (s2 + s1) % MOD;
    }
    (s2 << 16) | s1
}

fn push_png_chunk(out: &mut Vec<u8>, chunk_type: [u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(&chunk_type);
    out.extend_from_slice(data);
    let checksum = crc32(&out[start..]);
    out.extend_from_slice(&checksum.to_be_bytes());
}

/// Encode tightly packed RGBA8 pixels into a valid deterministic PNG using stored zlib blocks
/// (pure safe Rust, zero external crates).
pub fn encode_rgba_png_uncompressed(
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<Vec<u8>, GpuError> {
    let row_bytes = (width as usize)
        .checked_mul(4)
        .ok_or_else(|| GpuError::Capacity("PNG row size overflow".into()))?;
    let expected = row_bytes
        .checked_mul(height as usize)
        .ok_or_else(|| GpuError::Capacity("PNG image size overflow".into()))?;
    if width == 0 || height == 0 || rgba.len() != expected {
        return Err(GpuError::Invalid(format!(
            "PNG encoder expected {expected} bytes for {width}x{height}, got {}",
            rgba.len()
        )));
    }

    // Build raw PNG scanlines (filter byte 0 = None per row).
    let mut raw = Vec::with_capacity((row_bytes + 1) * height as usize);
    for y in 0..height as usize {
        raw.push(0u8);
        let start = y * row_bytes;
        raw.extend_from_slice(&rgba[start..start + row_bytes]);
    }

    // Wrap raw scanlines in RFC 1950 zlib stream with uncompressed DEFLATE stored blocks (<= 65535 B each).
    let mut zlib = Vec::with_capacity(raw.len() + (raw.len() / 65535 + 1) * 5 + 6);
    zlib.push(0x78); // CMF: DEFLATE, 32K window
    zlib.push(0x01); // FLG: FCHECK satisfies (0x78*256 + 0x01) % 31 == 0
    let mut offset = 0usize;
    while offset < raw.len() {
        let chunk_len = (raw.len() - offset).min(65535);
        let is_final = offset + chunk_len >= raw.len();
        zlib.push(u8::from(is_final)); // BFINAL + BTYPE=00 (stored)
        let len16 = chunk_len as u16;
        zlib.extend_from_slice(&len16.to_le_bytes());
        zlib.extend_from_slice(&(!len16).to_le_bytes());
        zlib.extend_from_slice(&raw[offset..offset + chunk_len]);
        offset += chunk_len;
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut out = Vec::with_capacity(zlib.len() + 64);
    out.extend_from_slice(b"\x89PNG\r\n\x1a\n");

    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = 8; // bit depth
    ihdr[9] = 6; // color type: RGBA
    ihdr[10] = 0; // compression
    ihdr[11] = 0; // filter
    ihdr[12] = 0; // interlace
    push_png_chunk(&mut out, *b"IHDR", &ihdr);
    push_png_chunk(&mut out, *b"IDAT", &zlib);
    push_png_chunk(&mut out, *b"IEND", &[]);
    Ok(out)
}
