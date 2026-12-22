//! Pure-WGSL BVH2 High-Poly to Low-Poly PBR Map Baker (`shaders/high_to_low_bake.wgsl`).
//!
//! Raycasts a high-poly triangle mesh via a deterministic flat BVH2 onto low-poly UV-rasterized
//! texels (up to `4096×4096`), baking tangent-space normal, signed height (displacement),
//! ambient occlusion, and internal thickness maps in a single compute pass per chunk.
//! Never silently falls back to CPU execution.

use crate::ao_compute::GpuBvhNode;
use crate::pbr_compute::{GpuPbrTexel, MAX_PBR_RESOLUTION, rasterize_mesh_uv_texels};
use crate::{GpuContext, GpuError, HIGH_TO_LOW_BAKE_SHADER_SOURCE};
use bytemuck::{Pod, Zeroable};
use mesh_model::{PolyMesh, VertexId};
use std::collections::BTreeMap;

const LEAF_FLAG: u32 = 0x8000_0000;
const LEAF_MAX_TRIS: usize = 4;

/// Uniform parameters matching `HighToLowParams` in `shaders/high_to_low_bake.wgsl` (48 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
struct GpuHighToLowParams {
    counts: [u32; 4],
    ray_cfg: [f32; 4],
    seed_cfg: [f32; 4],
}

/// High-poly triangle with smooth vertex normals matching `GpuHighTri` (96 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct GpuHighTri {
    pub v0: [f32; 3],
    pub _pad0: f32,
    pub e1: [f32; 3],
    pub _pad1: f32,
    pub e2: [f32; 3],
    pub _pad2: f32,
    pub n0: [f32; 3],
    pub _pad3: f32,
    pub n1: [f32; 3],
    pub _pad4: f32,
    pub n2: [f32; 3],
    pub _pad5: f32,
}

/// Configuration for [`GpuHighToLowBaker::bake`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HighToLowGpuOptions {
    /// Square output texture resolution in pixels (`64..=4096`, default `512`).
    pub resolution: u32,
    /// Outward cage offset along low-poly normal (`None` = `0.08 * bbox_diag`).
    pub cage_distance: Option<f32>,
    /// Maximum ray search distance (`None` = `0.25 * bbox_diag`).
    pub max_ray_distance: Option<f32>,
    /// Cosine-hemisphere AO ray count (`4..=64`, default `16`).
    pub ao_samples: u32,
    /// Maximum AO occlusion distance (`None` = `0.35 * bbox_diag`).
    pub ao_radius: Option<f32>,
    /// Inverted-normal hemisphere ray count for thickness (`4..=32`, default `12`).
    pub thickness_samples: u32,
    /// Maximum thickness ray distance (`None` = `0.5 * bbox_diag`).
    pub thickness_radius: Option<f32>,
    /// Normal bias to avoid self-intersection (default `1e-3`).
    pub bias: f32,
    /// Deterministic RNG seed.
    pub seed: u32,
}

impl Default for HighToLowGpuOptions {
    fn default() -> Self {
        Self {
            resolution: 512,
            cage_distance: None,
            max_ray_distance: None,
            ao_samples: 16,
            ao_radius: None,
            thickness_samples: 12,
            thickness_radius: None,
            bias: 1.0e-3,
            seed: 42,
        }
    }
}

/// Raw GPU-baked high-to-low PBR maps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HighToLowGpuOutput {
    pub width: u32,
    pub height: u32,
    /// `width * height * 4` bytes (OpenGL tangent-space normal RGBA8).
    pub normal_rgba: Vec<u8>,
    /// `width * height` bytes (8-bit ambient occlusion).
    pub ao_gray: Vec<u8>,
    /// `width * height` bytes (8-bit signed height/displacement, neutral `128`).
    pub height_gray: Vec<u8>,
    /// `width * height` bytes (8-bit internal thickness).
    pub thickness_gray: Vec<u8>,
    /// Number of valid UV-rasterized texels baked.
    pub rasterized_texels: usize,
}

#[derive(Clone, Copy)]
struct BuildHighTri {
    tri: GpuHighTri,
    bmin: [f32; 3],
    bmax: [f32; 3],
    centroid: [f32; 3],
    source_order: u32,
}

fn aabb_union(
    a_min: [f32; 3],
    a_max: [f32; 3],
    b_min: [f32; 3],
    b_max: [f32; 3],
) -> ([f32; 3], [f32; 3]) {
    (
        [
            a_min[0].min(b_min[0]),
            a_min[1].min(b_min[1]),
            a_min[2].min(b_min[2]),
        ],
        [
            a_max[0].max(b_max[0]),
            a_max[1].max(b_max[1]),
            a_max[2].max(b_max[2]),
        ],
    )
}

fn build_recursive(
    items: &mut [BuildHighTri],
    first_offset: usize,
    nodes: &mut Vec<GpuBvhNode>,
) -> u32 {
    let node_idx = nodes.len() as u32;
    let mut bmin = [f32::INFINITY; 3];
    let mut bmax = [f32::NEG_INFINITY; 3];
    let mut cmin = [f32::INFINITY; 3];
    let mut cmax = [f32::NEG_INFINITY; 3];
    for it in items.iter() {
        (bmin, bmax) = aabb_union(bmin, bmax, it.bmin, it.bmax);
        (cmin, cmax) = aabb_union(cmin, cmax, it.centroid, it.centroid);
    }

    if items.len() <= LEAF_MAX_TRIS {
        nodes.push(GpuBvhNode {
            bounds_min: bmin,
            left_or_first: first_offset as u32,
            bounds_max: bmax,
            count_or_right: LEAF_FLAG | (items.len() as u32),
        });
        return node_idx;
    }

    let ext = [cmax[0] - cmin[0], cmax[1] - cmin[1], cmax[2] - cmin[2]];
    let axis = if ext[0] >= ext[1] && ext[0] >= ext[2] {
        0
    } else if ext[1] >= ext[2] {
        1
    } else {
        2
    };

    items.sort_by(|a, b| {
        a.centroid[axis]
            .total_cmp(&b.centroid[axis])
            .then_with(|| a.source_order.cmp(&b.source_order))
    });
    let mid = items.len() / 2;

    nodes.push(GpuBvhNode {
        bounds_min: bmin,
        left_or_first: 0,
        bounds_max: bmax,
        count_or_right: 0,
    });
    let (left_slice, right_slice) = items.split_at_mut(mid);
    let left_child = build_recursive(left_slice, first_offset, nodes);
    let right_child = build_recursive(right_slice, first_offset + mid, nodes);
    nodes[node_idx as usize].left_or_first = left_child;
    nodes[node_idx as usize].count_or_right = right_child;
    node_idx
}

fn normalize3(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l > 1.0e-12 && l.is_finite() {
        [v[0] / l, v[1] / l, v[2] / l]
    } else {
        [0.0, 0.0, 1.0]
    }
}

fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn compute_smooth_vertex_normals(mesh: &PolyMesh) -> BTreeMap<VertexId, [f32; 3]> {
    let mut accum: BTreeMap<VertexId, [f64; 3]> = BTreeMap::new();
    for face in mesh.faces.values() {
        if face.vertices.len() < 3 {
            continue;
        }
        let Some(&p0) = mesh.vertices.get(&face.vertices[0]) else {
            continue;
        };
        for i in 1..(face.vertices.len() - 1) {
            let (Some(&p1), Some(&p2)) = (
                mesh.vertices.get(&face.vertices[i]),
                mesh.vertices.get(&face.vertices[i + 1]),
            ) else {
                continue;
            };
            let e1 = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
            let e2 = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
            let n = cross3(e1, e2);
            for vid in [face.vertices[0], face.vertices[i], face.vertices[i + 1]] {
                let slot = accum.entry(vid).or_insert([0.0; 3]);
                slot[0] += f64::from(n[0]);
                slot[1] += f64::from(n[1]);
                slot[2] += f64::from(n[2]);
            }
        }
    }
    accum
        .into_iter()
        .map(|(vid, v)| {
            let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            let n = if len > 1.0e-12 && len.is_finite() {
                [
                    (v[0] / len) as f32,
                    (v[1] / len) as f32,
                    (v[2] / len) as f32,
                ]
            } else {
                [0.0, 0.0, 1.0]
            };
            (vid, n)
        })
        .collect()
}

/// Build a deterministic flat BVH2 with smooth vertex normals over all triangulated faces of `mesh`.
pub fn build_high_poly_bvh2(
    mesh: &PolyMesh,
) -> Result<(Vec<GpuBvhNode>, Vec<GpuHighTri>), GpuError> {
    let v_normals = compute_smooth_vertex_normals(mesh);
    let mut items = Vec::new();
    let mut order = 0u32;
    for face in mesh.faces.values() {
        if face.vertices.len() < 3 {
            continue;
        }
        let id0 = face.vertices[0];
        let Some(&v0) = mesh.vertices.get(&id0) else {
            return Err(GpuError::Invalid("face references missing vertex".into()));
        };
        for i in 1..(face.vertices.len() - 1) {
            let id1 = face.vertices[i];
            let id2 = face.vertices[i + 1];
            let (Some(&v1), Some(&v2)) = (mesh.vertices.get(&id1), mesh.vertices.get(&id2)) else {
                return Err(GpuError::Invalid("face references missing vertex".into()));
            };
            let e1 = [v1[0] - v0[0], v1[1] - v0[1], v1[2] - v0[2]];
            let e2 = [v2[0] - v0[0], v2[1] - v0[1], v2[2] - v0[2]];
            let fn_def = normalize3(cross3(e1, e2));
            let n0 = v_normals.get(&id0).copied().unwrap_or(fn_def);
            let n1 = v_normals.get(&id1).copied().unwrap_or(fn_def);
            let n2 = v_normals.get(&id2).copied().unwrap_or(fn_def);
            let bmin = [
                v0[0].min(v1[0]).min(v2[0]),
                v0[1].min(v1[1]).min(v2[1]),
                v0[2].min(v1[2]).min(v2[2]),
            ];
            let bmax = [
                v0[0].max(v1[0]).max(v2[0]),
                v0[1].max(v1[1]).max(v2[1]),
                v0[2].max(v1[2]).max(v2[2]),
            ];
            let centroid = [
                (v0[0] + v1[0] + v2[0]) * (1.0 / 3.0),
                (v0[1] + v1[1] + v2[1]) * (1.0 / 3.0),
                (v0[2] + v1[2] + v2[2]) * (1.0 / 3.0),
            ];
            items.push(BuildHighTri {
                tri: GpuHighTri {
                    v0,
                    _pad0: 0.0,
                    e1,
                    _pad1: 0.0,
                    e2,
                    _pad2: 0.0,
                    n0,
                    _pad3: 0.0,
                    n1,
                    _pad4: 0.0,
                    n2,
                    _pad5: 0.0,
                },
                bmin,
                bmax,
                centroid,
                source_order: order,
            });
            order = order.saturating_add(1);
        }
    }

    if items.is_empty() {
        return Err(GpuError::Invalid(
            "high-poly mesh contains zero triangles for BVH2".into(),
        ));
    }

    let mut nodes = Vec::with_capacity(items.len() * 2);
    build_recursive(&mut items, 0, &mut nodes);
    let tris = items.into_iter().map(|it| it.tri).collect();
    Ok((nodes, tris))
}

fn mesh_bbox_diag(mesh: &PolyMesh) -> f32 {
    let mut bmin = [f64::INFINITY; 3];
    let mut bmax = [f64::NEG_INFINITY; 3];
    for p in mesh.vertices.values() {
        for i in 0..3 {
            bmin[i] = bmin[i].min(f64::from(p[i]));
            bmax[i] = bmax[i].max(f64::from(p[i]));
        }
    }
    let dx = (bmax[0] - bmin[0]).max(0.0);
    let dy = (bmax[1] - bmin[1]).max(0.0);
    let dz = (bmax[2] - bmin[2]).max(0.0);
    ((dx * dx + dy * dy + dz * dz).sqrt() as f32).max(1.0e-3)
}

/// GPU BVH2 high-to-low normal/AO/height/thickness baker (`shaders/high_to_low_bake.wgsl`).
pub struct GpuHighToLowBaker {
    owner: u64,
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::ComputePipeline,
}

impl GpuHighToLowBaker {
    /// Compile and validate `shaders/high_to_low_bake.wgsl` on the configured GPU context.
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
                label: Some("high to low bake layout"),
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
                label: Some("high_to_low_bake.wgsl"),
                source: wgpu::ShaderSource::Wgsl(HIGH_TO_LOW_BAKE_SHADER_SOURCE.into()),
            });
        let pipeline_layout = ctx
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("high to low bake pipeline layout"),
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            });
        let pipeline = ctx
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("bake_high_to_low"),
                layout: Some(&pipeline_layout),
                module: &shader,
                entry_point: Some("bake_high_to_low"),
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

    /// Bake normal, AO, height, and thickness maps from `high_poly` onto `low_poly`'s UV0 layout.
    pub fn bake(
        &self,
        ctx: &GpuContext,
        low_poly: &PolyMesh,
        high_poly: &PolyMesh,
        options: &HighToLowGpuOptions,
    ) -> Result<HighToLowGpuOutput, GpuError> {
        let res = options.resolution;
        if !(64..=MAX_PBR_RESOLUTION).contains(&res) {
            return Err(GpuError::Invalid(format!(
                "high-to-low bake resolution {res} must be in 64..={MAX_PBR_RESOLUTION}"
            )));
        }
        let texels = rasterize_mesh_uv_texels(low_poly, res, res)?;
        let (nodes, tris) = build_high_poly_bvh2(high_poly)?;
        let diag = mesh_bbox_diag(low_poly).max(mesh_bbox_diag(high_poly));
        let mut resolved = *options;
        resolved.cage_distance.get_or_insert(diag * 0.08);
        resolved.max_ray_distance.get_or_insert(diag * 0.25);
        resolved.ao_radius.get_or_insert(diag * 0.35);
        resolved.thickness_radius.get_or_insert(diag * 0.5);
        self.bake_texels(ctx, res, res, &texels, &nodes, &tris, &resolved)
    }

    /// Bake directly from pre-rasterized low-poly UV texels and a prebuilt high-poly BVH2.
    #[allow(clippy::too_many_arguments)]
    pub fn bake_texels(
        &self,
        ctx: &GpuContext,
        width: u32,
        height: u32,
        texels: &[GpuPbrTexel],
        nodes: &[GpuBvhNode],
        tris: &[GpuHighTri],
        options: &HighToLowGpuOptions,
    ) -> Result<HighToLowGpuOutput, GpuError> {
        if self.owner != ctx.id {
            return Err(GpuError::Invalid(
                "high-to-low baker belongs to a different GPU context".into(),
            ));
        }
        if width == 0 || height == 0 || width > MAX_PBR_RESOLUTION || height > MAX_PBR_RESOLUTION {
            return Err(GpuError::Capacity(format!(
                "high-to-low bake dimensions {width}x{height} out of range 1..={MAX_PBR_RESOLUTION}"
            )));
        }
        let total = (width as usize) * (height as usize);
        if texels.len() != total {
            return Err(GpuError::Invalid(format!(
                "expected {total} texels for {width}x{height}, got {}",
                texels.len()
            )));
        }
        if !(4..=64).contains(&options.ao_samples) {
            return Err(GpuError::Invalid("ao_samples must be in 4..=64".into()));
        }
        if !(4..=32).contains(&options.thickness_samples) {
            return Err(GpuError::Invalid(
                "thickness_samples must be in 4..=32".into(),
            ));
        }

        let cage_distance = options.cage_distance.unwrap_or(0.08).max(1.0e-4);
        let max_ray_distance = options.max_ray_distance.unwrap_or(0.25).max(1.0e-4);
        let ao_radius = options.ao_radius.unwrap_or(0.35).max(1.0e-4);
        let thickness_radius = options.thickness_radius.unwrap_or(0.5).max(1.0e-4);

        let nodes_buf = ctx.init(bytemuck::cast_slice(nodes), "h2l_bvh_nodes");
        let tris_buf = ctx.init(bytemuck::cast_slice(tris), "h2l_bvh_tris");

        let max_binding = ctx.limits().max_storage_buffer_binding_size as usize;
        let max_wg = ctx.limits().max_compute_workgroups_per_dimension as usize;
        let chunk_by_mem = (max_binding.min(48 * 1024 * 1024)) / std::mem::size_of::<GpuPbrTexel>();
        let chunk_size = chunk_by_mem.min(max_wg.saturating_mul(64)).max(64);

        let mut normal_rgba = Vec::with_capacity(total * 4);
        let mut ao_gray = Vec::with_capacity(total);
        let mut height_gray = Vec::with_capacity(total);
        let mut thickness_gray = Vec::with_capacity(total);
        let rasterized_texels = texels.iter().filter(|t| t.valid != 0).count();

        let mut offset = 0usize;
        while offset < total {
            let count = (total - offset).min(chunk_size);
            let out_bytes = ctx.bytes(count, 4)?;
            let params = GpuHighToLowParams {
                counts: [
                    count as u32,
                    nodes.len() as u32,
                    tris.len() as u32,
                    options.ao_samples,
                ],
                ray_cfg: [cage_distance, max_ray_distance, ao_radius, thickness_radius],
                seed_cfg: [
                    options.bias.max(1.0e-5),
                    f32::from_bits(options.seed),
                    f32::from_bits(offset as u32),
                    f32::from_bits(options.thickness_samples),
                ],
            };

            let scopes = crate::error_scopes(&ctx.device);
            let params_buf = ctx.init_uniform(bytemuck::bytes_of(&params), "h2l_params");
            let texels_buf = ctx.init(
                bytemuck::cast_slice(&texels[offset..offset + count]),
                "h2l_texels",
            );
            let normal_buf = ctx.allocate(out_bytes, "h2l_normal_out");
            let ao_buf = ctx.allocate(out_bytes, "h2l_ao_out");
            let height_buf = ctx.allocate(out_bytes, "h2l_height_out");
            let thick_buf = ctx.allocate(out_bytes, "h2l_thick_out");

            let bind_group = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("high to low bake bind group"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: params_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: nodes_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: tris_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: texels_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: normal_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: ao_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 6,
                        resource: height_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 7,
                        resource: thick_buf.as_entire_binding(),
                    },
                ],
            });

            let mut encoder = ctx.device.create_command_encoder(&Default::default());
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("bake_high_to_low"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.dispatch_workgroups((count as u32).div_ceil(64), 1, 1);
            }
            ctx.queue.submit([encoder.finish()]);
            pollster::block_on(crate::finish_scopes(scopes))?;

            let norm_raw = ctx.read(&normal_buf, out_bytes)?;
            let ao_raw = ctx.read(&ao_buf, out_bytes)?;
            let h_raw = ctx.read(&height_buf, out_bytes)?;
            let t_raw = ctx.read(&thick_buf, out_bytes)?;

            normal_rgba.extend_from_slice(&norm_raw);
            for px in ao_raw.as_chunks::<4>().0 {
                ao_gray.push(px[0]);
            }
            for px in h_raw.as_chunks::<4>().0 {
                height_gray.push(px[0]);
            }
            for px in t_raw.as_chunks::<4>().0 {
                thickness_gray.push(px[0]);
            }
            offset += count;
        }

        Ok(HighToLowGpuOutput {
            width,
            height,
            normal_rgba,
            ao_gray,
            height_gray,
            thickness_gray,
            rasterized_texels,
        })
    }
}
