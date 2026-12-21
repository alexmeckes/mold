//! Pure-WGSL BVH2 ray-traced cosine-hemisphere Ambient Occlusion baker.
//!
//! Builds a deterministic flat BVH2 over `&PolyMesh` triangles, uploads the node/triangle
//! storage buffers to the GPU, dispatches `shaders/bvh_ao_bake.wgsl` (`@workgroup_size(64)`),
//! and reads back per-texel AO values in `[0.0, 1.0]`. Never silently falls back to CPU.

use crate::{BVH_AO_SHADER_SOURCE, GpuContext, GpuError};
use bytemuck::{Pod, Zeroable};
use mesh_model::PolyMesh;

const LEAF_FLAG: u32 = 0x8000_0000;
const LEAF_MAX_TRIS: usize = 4;

/// Uniform parameters matching `AoParams` in `shaders/bvh_ao_bake.wgsl` (32 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct GpuAoParams {
    /// `[texel_count, node_count, tri_count, ao_samples]`.
    pub counts: [u32; 4],
    /// `[max_distance, bias, f32::from_bits(base_seed), f32::from_bits(texel_offset)]`.
    pub ray_cfg: [f32; 4],
}

/// Flat std430 BVH2 node matching `BvhNode` in `shaders/bvh_ao_bake.wgsl` (32 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct GpuBvhNode {
    pub bounds_min: [f32; 3],
    pub left_or_first: u32,
    pub bounds_max: [f32; 3],
    pub count_or_right: u32,
}

/// Precomputed triangle for Möller–Trumbore intersection matching `GpuTri` (48 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct GpuTri {
    pub v0: [f32; 3],
    pub _pad0: f32,
    pub e1: [f32; 3],
    pub _pad1: f32,
    pub e2: [f32; 3],
    pub _pad2: f32,
}

/// Per-texel world-space ray origin & surface normal matching `AoTexel` (32 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct GpuAoTexel {
    pub position: [f32; 3],
    pub valid: u32,
    pub normal: [f32; 3],
    pub seed: u32,
}

/// Configuration for [`GpuAoBaker::bake_ao`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AoBakeOptions {
    /// Cosine-hemisphere rays per texel (`4..=64`).
    pub ao_samples: u32,
    /// Maximum ray occlusion distance in world units.
    pub max_distance: f32,
    /// Normal offset bias to avoid self-intersection.
    pub bias: f32,
    /// Deterministic RNG rotation seed.
    pub seed: u32,
}

impl Default for AoBakeOptions {
    fn default() -> Self {
        Self {
            ao_samples: 16,
            max_distance: 1.5,
            bias: 1.0e-3,
            seed: 42,
        }
    }
}

#[derive(Clone, Copy)]
struct BuildTri {
    tri: GpuTri,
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
    items: &mut [BuildTri],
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

/// Build a deterministic flat BVH2 over all triangulated faces of `mesh`.
pub fn build_bvh2(mesh: &PolyMesh) -> Result<(Vec<GpuBvhNode>, Vec<GpuTri>), GpuError> {
    let mut items = Vec::new();
    let mut order = 0u32;
    for face in mesh.faces.values() {
        if face.vertices.len() < 3 {
            continue;
        }
        let Some(&v0) = mesh.vertices.get(&face.vertices[0]) else {
            return Err(GpuError::Invalid("face references missing vertex".into()));
        };
        for i in 1..(face.vertices.len() - 1) {
            let (Some(&v1), Some(&v2)) = (
                mesh.vertices.get(&face.vertices[i]),
                mesh.vertices.get(&face.vertices[i + 1]),
            ) else {
                return Err(GpuError::Invalid("face references missing vertex".into()));
            };
            let e1 = [v1[0] - v0[0], v1[1] - v0[1], v1[2] - v0[2]];
            let e2 = [v2[0] - v0[0], v2[1] - v0[1], v2[2] - v0[2]];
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
            items.push(BuildTri {
                tri: GpuTri {
                    v0,
                    _pad0: 0.0,
                    e1,
                    _pad1: 0.0,
                    e2,
                    _pad2: 0.0,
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
            "mesh contains zero triangles for BVH2".into(),
        ));
    }

    let mut nodes = Vec::with_capacity(items.len() * 2);
    build_recursive(&mut items, 0, &mut nodes);
    let tris = items.into_iter().map(|it| it.tri).collect();
    Ok((nodes, tris))
}

/// GPU BVH2 ray-traced AO compute pipeline (`shaders/bvh_ao_bake.wgsl`).
pub struct GpuAoBaker {
    owner: u64,
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::ComputePipeline,
}

impl GpuAoBaker {
    /// Compile and validate `shaders/bvh_ao_bake.wgsl` on the configured GPU context.
    pub fn new(ctx: &GpuContext) -> Result<Self, GpuError> {
        let scopes = crate::error_scopes(&ctx.device);
        let layout = ctx
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("bvh ao bake layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 4,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: false },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });
        let shader = ctx
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("bvh_ao_bake.wgsl"),
                source: wgpu::ShaderSource::Wgsl(BVH_AO_SHADER_SOURCE.into()),
            });
        let pipeline_layout = ctx
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("bvh ao pipeline layout"),
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            });
        let pipeline = ctx
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("bake_bvh_ao"),
                layout: Some(&pipeline_layout),
                module: &shader,
                entry_point: Some("bake_bvh_ao"),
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

    /// Build a flat BVH2 from `mesh` and bake per-texel AO on the GPU.
    pub fn bake_ao(
        &self,
        ctx: &GpuContext,
        mesh: &PolyMesh,
        texels: &[GpuAoTexel],
        options: &AoBakeOptions,
    ) -> Result<Vec<f32>, GpuError> {
        let (nodes, tris) = build_bvh2(mesh)?;
        self.bake_ao_from_bvh(ctx, &nodes, &tris, texels, options)
    }

    /// Bake per-texel AO on the GPU from a prebuilt BVH2.
    pub fn bake_ao_from_bvh(
        &self,
        ctx: &GpuContext,
        nodes: &[GpuBvhNode],
        tris: &[GpuTri],
        texels: &[GpuAoTexel],
        options: &AoBakeOptions,
    ) -> Result<Vec<f32>, GpuError> {
        if self.owner != ctx.id {
            return Err(GpuError::Invalid(
                "AO baker belongs to a different GPU context".into(),
            ));
        }
        if texels.is_empty() {
            return Ok(Vec::new());
        }
        if !(4..=64).contains(&options.ao_samples) {
            return Err(GpuError::Invalid("ao_samples must be in 4..=64".into()));
        }
        if !options.max_distance.is_finite()
            || options.max_distance <= 0.0
            || !options.bias.is_finite()
            || options.bias < 0.0
        {
            return Err(GpuError::Invalid("invalid AO max_distance or bias".into()));
        }

        let nodes_buf = ctx.init(bytemuck::cast_slice(nodes), "bvh_nodes");
        let tris_buf = ctx.init(bytemuck::cast_slice(tris), "bvh_tris");

        let max_binding = ctx.limits().max_storage_buffer_binding_size;
        let max_wg = ctx.limits().max_compute_workgroups_per_dimension as usize;
        let max_texels_by_mem = (max_binding as usize) / std::mem::size_of::<GpuAoTexel>();
        let max_texels_by_wg = max_wg.saturating_mul(64);
        let chunk_size = max_texels_by_mem.min(max_texels_by_wg).max(64);

        let mut output = Vec::with_capacity(texels.len());
        let mut offset = 0usize;
        while offset < texels.len() {
            let count = (texels.len() - offset).min(chunk_size);
            let slice = &texels[offset..offset + count];
            let out_bytes = ctx.bytes(count, 4)?;
            let params = GpuAoParams {
                counts: [
                    count as u32,
                    nodes.len() as u32,
                    tris.len() as u32,
                    options.ao_samples,
                ],
                ray_cfg: [
                    options.max_distance,
                    options.bias,
                    f32::from_bits(options.seed),
                    f32::from_bits(offset as u32),
                ],
            };

            let scopes = crate::error_scopes(&ctx.device);
            let params_buf = ctx.init_uniform(bytemuck::bytes_of(&params), "ao_params");
            let texels_buf = ctx.init(bytemuck::cast_slice(slice), "ao_texels");
            let out_buf = ctx.allocate(out_bytes, "ao_out");

            let bind_group = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("bvh ao bind group"),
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
                        resource: out_buf.as_entire_binding(),
                    },
                ],
            });
            let mut encoder = ctx.device.create_command_encoder(&Default::default());
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("bake_bvh_ao"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.dispatch_workgroups((count as u32).div_ceil(64), 1, 1);
            }
            ctx.queue.submit([encoder.finish()]);
            pollster::block_on(crate::finish_scopes(scopes))?;

            let raw = ctx.read(&out_buf, out_bytes)?;
            for chunk in raw.as_chunks::<4>().0.iter().take(count) {
                output.push(f32::from_le_bytes(*chunk));
            }
            offset += count;
        }

        Ok(output)
    }
}

/// Separate explicit CPU BVH2 AO reference oracle for parity verification against GPU.
/// Never invoked as a fallback from [`GpuAoBaker`].
pub fn cpu_bake_ao(
    nodes: &[GpuBvhNode],
    tris: &[GpuTri],
    texels: &[GpuAoTexel],
    options: &AoBakeOptions,
) -> Vec<f32> {
    fn pcg_hash(v_in: u32) -> u32 {
        let state = v_in.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
        let word = ((state >> ((state >> 28).wrapping_add(4))) ^ state).wrapping_mul(277_803_737);
        (word >> 22) ^ word
    }
    fn halton2(mut i: u32) -> f32 {
        let mut f = 0.5f32;
        let mut r = 0.0f32;
        while i > 0 {
            r += f * (i & 1) as f32;
            i >>= 1;
            f *= 0.5;
        }
        r
    }
    fn halton3(mut i: u32) -> f32 {
        let mut f = 1.0f32 / 3.0;
        let mut r = 0.0f32;
        while i > 0 {
            let q = i / 3;
            let rem = i - q * 3;
            r += f * rem as f32;
            i = q;
            f *= 1.0 / 3.0;
        }
        r
    }
    fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
        a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
    }
    fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    }
    fn norm(v: [f32; 3]) -> [f32; 3] {
        let l = dot(v, v).sqrt().max(1e-12);
        [v[0] / l, v[1] / l, v[2] / l]
    }
    fn hit_aabb(
        ro: [f32; 3],
        inv_d: [f32; 3],
        bmin: [f32; 3],
        bmax: [f32; 3],
        t_min: f32,
        t_max: f32,
    ) -> bool {
        let mut tn = t_min;
        let mut tf = t_max;
        for a in 0..3 {
            let t0 = (bmin[a] - ro[a]) * inv_d[a];
            let t1 = (bmax[a] - ro[a]) * inv_d[a];
            tn = tn.max(t0.min(t1));
            tf = tf.min(t0.max(t1));
        }
        tf >= tn
    }
    fn hit_tri(ro: [f32; 3], rd: [f32; 3], tri: &GpuTri, t_min: f32, t_max: f32) -> bool {
        let h = cross(rd, tri.e2);
        let a = dot(tri.e1, h);
        if a.abs() < 1e-10 {
            return false;
        }
        let f = 1.0 / a;
        let s = [ro[0] - tri.v0[0], ro[1] - tri.v0[1], ro[2] - tri.v0[2]];
        let u = f * dot(s, h);
        if !(0.0..=1.0).contains(&u) {
            return false;
        }
        let q = cross(s, tri.e1);
        let v = f * dot(rd, q);
        if v < 0.0 || (u + v) > 1.0 {
            return false;
        }
        let t = f * dot(tri.e2, q);
        t > t_min && t < t_max
    }
    fn any_hit(
        nodes: &[GpuBvhNode],
        tris: &[GpuTri],
        ro: [f32; 3],
        rd: [f32; 3],
        t_min: f32,
        t_max: f32,
    ) -> bool {
        if nodes.is_empty() || tris.is_empty() {
            return false;
        }
        let inv_d = rd.map(|v| {
            if v.abs() < 1e-12 {
                if v >= 0.0 { 1e12 } else { -1e12 }
            } else {
                1.0 / v
            }
        });
        let mut stack = [0u32; 64];
        let mut sp = 1usize;
        while sp > 0 {
            sp -= 1;
            let node = &nodes[stack[sp] as usize];
            if !hit_aabb(ro, inv_d, node.bounds_min, node.bounds_max, t_min, t_max) {
                continue;
            }
            if (node.count_or_right & LEAF_FLAG) != 0 {
                let count = (node.count_or_right & 0x7fff_ffff) as usize;
                let first = node.left_or_first as usize;
                for k in 0..count {
                    if hit_tri(ro, rd, &tris[first + k], t_min, t_max) {
                        return true;
                    }
                }
            } else if sp + 2 <= 64 {
                stack[sp] = node.count_or_right;
                stack[sp + 1] = node.left_or_first;
                sp += 2;
            }
        }
        false
    }

    let samples = options.ao_samples.clamp(1, 64);
    texels
        .iter()
        .enumerate()
        .map(|(idx, tex)| {
            if tex.valid == 0 {
                return 1.0;
            }
            let n_len = dot(tex.normal, tex.normal).sqrt();
            if n_len < 1e-8 {
                return 1.0;
            }
            let n = [
                tex.normal[0] / n_len,
                tex.normal[1] / n_len,
                tex.normal[2] / n_len,
            ];
            let up = if n[0].abs() < 0.9 {
                [1.0, 0.0, 0.0]
            } else {
                [0.0, 1.0, 0.0]
            };
            let t = norm(cross(up, n));
            let b = cross(n, t);

            let h0 = pcg_hash(
                tex.seed
                    ^ (idx as u32).wrapping_mul(1_664_525)
                    ^ options.seed.wrapping_mul(22_695_477),
            );
            let h1 = pcg_hash(h0 ^ 0x9e37_79b9);
            let rot_u = (h0 & 0x00ff_ffff) as f32 * (1.0 / 16_777_216.0);
            let rot_v = (h1 & 0x00ff_ffff) as f32 * (1.0 / 16_777_216.0);
            let ro = [
                tex.position[0] + n[0] * options.bias,
                tex.position[1] + n[1] * options.bias,
                tex.position[2] + n[2] * options.bias,
            ];
            let mut occluded = 0u32;
            for s in 0..samples {
                let u1 = (halton2(s + 1) + rot_u).fract();
                let u2 = (halton3(s + 1) + rot_v).fract();
                let phi = std::f32::consts::TAU * u1;
                let r = u2.clamp(0.0, 0.999_999).sqrt();
                let z = (1.0 - u2).max(1e-6).sqrt();
                let lx = phi.cos() * r;
                let ly = phi.sin() * r;
                let rd = norm([
                    t[0] * lx + b[0] * ly + n[0] * z,
                    t[1] * lx + b[1] * ly + n[1] * z,
                    t[2] * lx + b[2] * ly + n[2] * z,
                ]);
                if any_hit(nodes, tris, ro, rd, 1e-5, options.max_distance) {
                    occluded += 1;
                }
            }
            (1.0 - occluded as f32 / samples as f32).clamp(0.0, 1.0)
        })
        .collect()
}
