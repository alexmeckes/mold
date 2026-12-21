//! High-resolution (`64^3`..`256^3`) WGSL 3D Signed Distance Field voxel grid evaluator.
//!
//! Evaluates flat arrays of [`GpuSdfOp`] (compiled from `mesh_model::game::sdf_blend::SdfNode`
//! or constructed directly) across an arbitrary 3D voxel grid on the configured GPU via
//! `shaders/sdf_grid.wgsl`. Never silently falls back to CPU execution.

use crate::{GpuContext, GpuError, SDF_GRID_SHADER_SOURCE};
use bytemuck::{Pod, Zeroable};
use mesh_model::game::sdf_blend::{SdfBoolOp, SdfNode, SdfPrimitiveKind};

/// Maximum voxel grid dimension per axis supported by [`GpuSdfEvaluator`].
pub const MAX_SDF_GRID_DIM: u32 = 256;

/// Primitive kind tags matching `shaders/sdf_grid.wgsl`.
pub const SDF_KIND_SPHERE: u32 = 0;
pub const SDF_KIND_CAPSULE: u32 = 1;
pub const SDF_KIND_ROUNDED_BOX: u32 = 2;
pub const SDF_KIND_ELLIPSOID: u32 = 3;
pub const SDF_KIND_TORUS: u32 = 4;
pub const SDF_KIND_CYLINDER: u32 = 5;

/// Boolean operation tags matching `shaders/sdf_grid.wgsl`.
pub const SDF_OP_UNION: u32 = 0;
pub const SDF_OP_SUBTRACT: u32 = 1;
pub const SDF_OP_INTERSECT: u32 = 2;

/// Flag bits packed into `GpuSdfOp::header[2]`.
pub const SDF_FLAG_MIRROR_X: u32 = 1 << 0;
pub const SDF_CAPSULE_SUBMODE_UNIFORM: u32 = 0 << 1;
pub const SDF_CAPSULE_SUBMODE_DUAL_SPHERE: u32 = 1 << 1;
pub const SDF_CAPSULE_SUBMODE_TAPERED: u32 = 2 << 1;

/// Uniform parameter block matching `SdfGridParams` in `shaders/sdf_grid.wgsl` (48 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct GpuSdfGridParams {
    /// `[origin.x, origin.y, origin.z, step]`.
    pub origin_step: [f32; 4],
    /// `[nx, ny, nz_band, op_count]`.
    pub dims_count: [u32; 4],
    /// `[z_offset, total_nz, 0, 0]`.
    pub band_info: [u32; 4],
}

/// Flat std430-aligned SDF primitive operation matching `SdfOp` in `shaders/sdf_grid.wgsl` (128 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct GpuSdfOp {
    /// `[kind, bool_op, flags, blend_radius.to_bits()]`.
    pub header: [u32; 4],
    pub p0: [f32; 4],
    pub p1: [f32; 4],
    pub p2: [f32; 4],
    pub rot0: [f32; 4],
    pub rot1: [f32; 4],
    pub rot2: [f32; 4],
    pub extra: [f32; 4],
}

impl GpuSdfOp {
    /// Construct a sphere primitive op.
    pub fn sphere(
        center: [f32; 3],
        radius: f32,
        bool_op: u32,
        blend_radius: f32,
        mirror_x: bool,
    ) -> Self {
        Self {
            header: [
                SDF_KIND_SPHERE,
                bool_op,
                u32::from(mirror_x) * SDF_FLAG_MIRROR_X,
                blend_radius.max(0.0).to_bits(),
            ],
            p0: [center[0], center[1], center[2], radius],
            p1: [0.0; 4],
            p2: [0.0; 4],
            rot0: [1.0, 0.0, 0.0, 0.0],
            rot1: [0.0, 1.0, 0.0, 0.0],
            rot2: [0.0, 0.0, 1.0, 0.0],
            extra: [0.0; 4],
        }
    }

    /// Construct a uniform or tapered capsule primitive op matching `sdf_blend.rs`.
    pub fn capsule(
        start: [f32; 3],
        end: [f32; 3],
        radius_start: f32,
        radius_end: f32,
        bool_op: u32,
        blend_radius: f32,
        mirror_x: bool,
    ) -> Self {
        let ba = [
            f64::from(end[0]) - f64::from(start[0]),
            f64::from(end[1]) - f64::from(start[1]),
            f64::from(end[2]) - f64::from(start[2]),
        ];
        let l2 = ba[0] * ba[0] + ba[1] * ba[1] + ba[2] * ba[2];
        let r0 = f64::from(radius_start);
        let r1 = f64::from(radius_end);
        let rr = r0 - r1;
        let a2 = l2 - rr * rr;
        let mirror_bit = u32::from(mirror_x) * SDF_FLAG_MIRROR_X;

        if l2 <= 1e-12 {
            return Self::sphere(
                start,
                radius_start.max(radius_end),
                bool_op,
                blend_radius,
                mirror_x,
            );
        }
        let il2 = 1.0 / l2;
        if rr.abs() <= 1e-9 {
            Self {
                header: [
                    SDF_KIND_CAPSULE,
                    bool_op,
                    mirror_bit | SDF_CAPSULE_SUBMODE_UNIFORM,
                    blend_radius.max(0.0).to_bits(),
                ],
                p0: [start[0], start[1], start[2], radius_start],
                p1: [ba[0] as f32, ba[1] as f32, ba[2] as f32, radius_end],
                p2: [il2 as f32, 0.0, 0.0, 0.0],
                rot0: [1.0, 0.0, 0.0, 0.0],
                rot1: [0.0, 1.0, 0.0, 0.0],
                rot2: [0.0, 0.0, 1.0, 0.0],
                extra: [0.0; 4],
            }
        } else if a2 <= 1e-12 {
            Self {
                header: [
                    SDF_KIND_CAPSULE,
                    bool_op,
                    mirror_bit | SDF_CAPSULE_SUBMODE_DUAL_SPHERE,
                    blend_radius.max(0.0).to_bits(),
                ],
                p0: [start[0], start[1], start[2], radius_start],
                p1: [end[0], end[1], end[2], radius_end],
                p2: [0.0; 4],
                rot0: [1.0, 0.0, 0.0, 0.0],
                rot1: [0.0, 1.0, 0.0, 0.0],
                rot2: [0.0, 0.0, 1.0, 0.0],
                extra: [0.0; 4],
            }
        } else {
            let k_coeff = rr.signum() * rr * rr * l2;
            Self {
                header: [
                    SDF_KIND_CAPSULE,
                    bool_op,
                    mirror_bit | SDF_CAPSULE_SUBMODE_TAPERED,
                    blend_radius.max(0.0).to_bits(),
                ],
                p0: [start[0], start[1], start[2], radius_start],
                p1: [ba[0] as f32, ba[1] as f32, ba[2] as f32, radius_end],
                p2: [l2 as f32, il2 as f32, rr as f32, a2 as f32],
                rot0: [1.0, 0.0, 0.0, k_coeff as f32],
                rot1: [0.0, 1.0, 0.0, 0.0],
                rot2: [0.0, 0.0, 1.0, 0.0],
                extra: [0.0; 4],
            }
        }
    }

    /// Construct an oriented rounded box op matching `sdf_blend.rs`.
    pub fn rounded_box(
        center: [f32; 3],
        half_extents: [f32; 3],
        radius: f32,
        rotation_deg: [f32; 3],
        bool_op: u32,
        blend_radius: f32,
        mirror_x: bool,
    ) -> Self {
        let inv_rot = mat3_transpose(&euler_xyz_matrix([
            f64::from(rotation_deg[0]),
            f64::from(rotation_deg[1]),
            f64::from(rotation_deg[2]),
        ]));
        let clamped_r = radius
            .max(0.0)
            .min(half_extents[0].min(half_extents[1]).min(half_extents[2]) * 0.999);
        let inner = [
            (half_extents[0] - clamped_r).max(0.0),
            (half_extents[1] - clamped_r).max(0.0),
            (half_extents[2] - clamped_r).max(0.0),
        ];
        Self {
            header: [
                SDF_KIND_ROUNDED_BOX,
                bool_op,
                u32::from(mirror_x) * SDF_FLAG_MIRROR_X,
                blend_radius.max(0.0).to_bits(),
            ],
            p0: [center[0], center[1], center[2], clamped_r],
            p1: [inner[0], inner[1], inner[2], clamped_r],
            p2: [0.0; 4],
            rot0: [
                inv_rot[0][0] as f32,
                inv_rot[0][1] as f32,
                inv_rot[0][2] as f32,
                0.0,
            ],
            rot1: [
                inv_rot[1][0] as f32,
                inv_rot[1][1] as f32,
                inv_rot[1][2] as f32,
                0.0,
            ],
            rot2: [
                inv_rot[2][0] as f32,
                inv_rot[2][1] as f32,
                inv_rot[2][2] as f32,
                0.0,
            ],
            extra: [0.0; 4],
        }
    }

    /// Construct an oriented ellipsoid op matching `sdf_blend.rs`.
    pub fn ellipsoid(
        center: [f32; 3],
        radii: [f32; 3],
        rotation_deg: [f32; 3],
        bool_op: u32,
        blend_radius: f32,
        mirror_x: bool,
    ) -> Self {
        let inv_rot = mat3_transpose(&euler_xyz_matrix([
            f64::from(rotation_deg[0]),
            f64::from(rotation_deg[1]),
            f64::from(rotation_deg[2]),
        ]));
        let rx = f64::from(radii[0]).max(1e-6);
        let ry = f64::from(radii[1]).max(1e-6);
        let rz = f64::from(radii[2]).max(1e-6);
        let inv_r = [1.0 / rx, 1.0 / ry, 1.0 / rz];
        let inv_r_sq = [
            inv_r[0] * inv_r[0],
            inv_r[1] * inv_r[1],
            inv_r[2] * inv_r[2],
        ];
        let min_r = rx.min(ry).min(rz);
        Self {
            header: [
                SDF_KIND_ELLIPSOID,
                bool_op,
                u32::from(mirror_x) * SDF_FLAG_MIRROR_X,
                blend_radius.max(0.0).to_bits(),
            ],
            p0: [center[0], center[1], center[2], min_r as f32],
            p1: [
                inv_r[0] as f32,
                inv_r[1] as f32,
                inv_r[2] as f32,
                min_r as f32,
            ],
            p2: [
                inv_r_sq[0] as f32,
                inv_r_sq[1] as f32,
                inv_r_sq[2] as f32,
                0.0,
            ],
            rot0: [
                inv_rot[0][0] as f32,
                inv_rot[0][1] as f32,
                inv_rot[0][2] as f32,
                0.0,
            ],
            rot1: [
                inv_rot[1][0] as f32,
                inv_rot[1][1] as f32,
                inv_rot[1][2] as f32,
                0.0,
            ],
            rot2: [
                inv_rot[2][0] as f32,
                inv_rot[2][1] as f32,
                inv_rot[2][2] as f32,
                0.0,
            ],
            extra: [0.0; 4],
        }
    }

    /// Construct an oriented torus op matching `sdf_blend.rs`.
    pub fn torus(
        center: [f32; 3],
        axis: [f32; 3],
        major_radius: f32,
        minor_radius: f32,
        bool_op: u32,
        blend_radius: f32,
        mirror_x: bool,
    ) -> Self {
        let len =
            (f64::from(axis[0]).powi(2) + f64::from(axis[1]).powi(2) + f64::from(axis[2]).powi(2))
                .sqrt();
        let n = if len > 1e-12 {
            [
                (f64::from(axis[0]) / len) as f32,
                (f64::from(axis[1]) / len) as f32,
                (f64::from(axis[2]) / len) as f32,
            ]
        } else {
            [0.0, 0.0, 1.0]
        };
        Self {
            header: [
                SDF_KIND_TORUS,
                bool_op,
                u32::from(mirror_x) * SDF_FLAG_MIRROR_X,
                blend_radius.max(0.0).to_bits(),
            ],
            p0: [center[0], center[1], center[2], major_radius],
            p1: [n[0], n[1], n[2], minor_radius],
            p2: [0.0; 4],
            rot0: [1.0, 0.0, 0.0, 0.0],
            rot1: [0.0, 1.0, 0.0, 0.0],
            rot2: [0.0, 0.0, 1.0, 0.0],
            extra: [0.0; 4],
        }
    }

    /// Construct an oriented capped cylinder op.
    pub fn cylinder(
        center: [f32; 3],
        axis: [f32; 3],
        radius: f32,
        half_height: f32,
        bool_op: u32,
        blend_radius: f32,
        mirror_x: bool,
    ) -> Self {
        let len =
            (f64::from(axis[0]).powi(2) + f64::from(axis[1]).powi(2) + f64::from(axis[2]).powi(2))
                .sqrt();
        let n = if len > 1e-12 {
            [
                (f64::from(axis[0]) / len) as f32,
                (f64::from(axis[1]) / len) as f32,
                (f64::from(axis[2]) / len) as f32,
            ]
        } else {
            [0.0, 0.0, 1.0]
        };
        Self {
            header: [
                SDF_KIND_CYLINDER,
                bool_op,
                u32::from(mirror_x) * SDF_FLAG_MIRROR_X,
                blend_radius.max(0.0).to_bits(),
            ],
            p0: [center[0], center[1], center[2], radius],
            p1: [n[0], n[1], n[2], half_height],
            p2: [0.0; 4],
            rot0: [1.0, 0.0, 0.0, 0.0],
            rot1: [0.0, 1.0, 0.0, 0.0],
            rot2: [0.0, 0.0, 1.0, 0.0],
            extra: [0.0; 4],
        }
    }
}

fn euler_xyz_matrix(deg: [f64; 3]) -> [[f64; 3]; 3] {
    let [rx, ry, rz] = deg.map(f64::to_radians);
    let (sx, cx) = rx.sin_cos();
    let (sy, cy) = ry.sin_cos();
    let (sz, cz) = rz.sin_cos();
    [
        [cz * cy, cz * sy * sx - sz * cx, cz * sy * cx + sz * sx],
        [sz * cy, sz * sy * sx + cz * cx, sz * sy * cx - cz * sx],
        [-sy, cy * sx, cy * cx],
    ]
}

fn mat3_transpose(m: &[[f64; 3]; 3]) -> [[f64; 3]; 3] {
    [
        [m[0][0], m[1][0], m[2][0]],
        [m[0][1], m[1][1], m[2][1]],
        [m[0][2], m[1][2], m[2][2]],
    ]
}

/// Convert `mesh_model::game::sdf_blend::SdfNode` (re-exported from `mold_presets::SdfNode`)
/// into GPU-ready flat [`GpuSdfOp`] records.
pub fn compile_sdf_nodes(nodes: &[SdfNode]) -> Result<Vec<GpuSdfOp>, GpuError> {
    if nodes.is_empty() {
        return Err(GpuError::Invalid("SDF node list must not be empty".into()));
    }
    let mut ops = Vec::with_capacity(nodes.len());
    for node in nodes {
        let bool_op = match node.op {
            SdfBoolOp::SmoothUnion => SDF_OP_UNION,
            SdfBoolOp::SmoothSubtract => SDF_OP_SUBTRACT,
            SdfBoolOp::SmoothIntersect => SDF_OP_INTERSECT,
        };
        if !node.blend_radius.is_finite() || node.blend_radius < 0.0 {
            return Err(GpuError::Invalid("invalid SDF blend_radius".into()));
        }
        let k = node.blend_radius as f32;
        let op = match node.kind {
            SdfPrimitiveKind::Sphere { center, radius } => {
                if !radius.is_finite() || radius <= 0.0 || !center.iter().all(|v| v.is_finite()) {
                    return Err(GpuError::Invalid("invalid SDF sphere".into()));
                }
                GpuSdfOp::sphere(
                    center.map(|v| v as f32),
                    radius as f32,
                    bool_op,
                    k,
                    node.mirror_x,
                )
            }
            SdfPrimitiveKind::Capsule {
                start,
                end,
                radius_start,
                radius_end,
            } => {
                if !radius_start.is_finite()
                    || radius_start <= 0.0
                    || !radius_end.is_finite()
                    || radius_end <= 0.0
                    || !start.iter().chain(end.iter()).all(|v| v.is_finite())
                {
                    return Err(GpuError::Invalid("invalid SDF capsule".into()));
                }
                GpuSdfOp::capsule(
                    start.map(|v| v as f32),
                    end.map(|v| v as f32),
                    radius_start as f32,
                    radius_end as f32,
                    bool_op,
                    k,
                    node.mirror_x,
                )
            }
            SdfPrimitiveKind::Ellipsoid {
                center,
                radii,
                rotation_deg,
            } => {
                if !radii.iter().all(|v| v.is_finite() && *v > 0.0)
                    || !center
                        .iter()
                        .chain(rotation_deg.iter())
                        .all(|v| v.is_finite())
                {
                    return Err(GpuError::Invalid("invalid SDF ellipsoid".into()));
                }
                GpuSdfOp::ellipsoid(
                    center.map(|v| v as f32),
                    radii.map(|v| v as f32),
                    rotation_deg.map(|v| v as f32),
                    bool_op,
                    k,
                    node.mirror_x,
                )
            }
            SdfPrimitiveKind::RoundedBox {
                center,
                half_extents,
                radius,
                rotation_deg,
            } => {
                if !half_extents.iter().all(|v| v.is_finite() && *v > 0.0)
                    || !radius.is_finite()
                    || radius < 0.0
                    || !center
                        .iter()
                        .chain(rotation_deg.iter())
                        .all(|v| v.is_finite())
                {
                    return Err(GpuError::Invalid("invalid SDF rounded box".into()));
                }
                GpuSdfOp::rounded_box(
                    center.map(|v| v as f32),
                    half_extents.map(|v| v as f32),
                    radius as f32,
                    rotation_deg.map(|v| v as f32),
                    bool_op,
                    k,
                    node.mirror_x,
                )
            }
            SdfPrimitiveKind::Torus {
                center,
                major_radius,
                minor_radius,
                axis,
            } => {
                if !major_radius.is_finite()
                    || major_radius <= 0.0
                    || !minor_radius.is_finite()
                    || minor_radius <= 0.0
                    || !center.iter().chain(axis.iter()).all(|v| v.is_finite())
                {
                    return Err(GpuError::Invalid("invalid SDF torus".into()));
                }
                GpuSdfOp::torus(
                    center.map(|v| v as f32),
                    axis.map(|v| v as f32),
                    major_radius as f32,
                    minor_radius as f32,
                    bool_op,
                    k,
                    node.mirror_x,
                )
            }
        };
        ops.push(op);
    }
    Ok(ops)
}

/// Evaluated 3D SDF scalar grid ready for Marching Tetrahedra isosurface extraction.
#[derive(Clone, Debug)]
pub struct SdfGridOutput {
    pub dims: [u32; 3],
    pub origin: [f32; 3],
    pub step: f32,
    /// Flattened scalar field indexed by `x + nx * (y + ny * z)`.
    pub values: Vec<f32>,
}

impl SdfGridOutput {
    /// Sample voxel `(x, y, z)` from the evaluated field.
    pub fn get(&self, x: u32, y: u32, z: u32) -> f32 {
        let nx = self.dims[0] as usize;
        let ny = self.dims[1] as usize;
        self.values[x as usize + nx * (y as usize + ny * z as usize)]
    }
}

/// GPU compute pipeline evaluating 3D SDF grids via `shaders/sdf_grid.wgsl`.
pub struct GpuSdfEvaluator {
    owner: u64,
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::ComputePipeline,
}

impl GpuSdfEvaluator {
    /// Compile and validate `shaders/sdf_grid.wgsl` on the configured GPU context.
    pub fn new(ctx: &GpuContext) -> Result<Self, GpuError> {
        let scopes = crate::error_scopes(&ctx.device);
        let layout = ctx
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("sdf grid compute layout"),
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
                label: Some("sdf_grid.wgsl"),
                source: wgpu::ShaderSource::Wgsl(SDF_GRID_SHADER_SOURCE.into()),
            });
        let pipeline_layout = ctx
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("sdf grid pipeline layout"),
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            });
        let pipeline = ctx
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("eval_sdf_grid"),
                layout: Some(&pipeline_layout),
                module: &shader,
                entry_point: Some("eval_sdf_grid"),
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

    /// Evaluate a list of [`SdfNode`]s on the GPU across `[nx, ny, nz]`.
    pub fn evaluate_nodes(
        &self,
        ctx: &GpuContext,
        nodes: &[SdfNode],
        origin: [f32; 3],
        step: f32,
        dims: [u32; 3],
    ) -> Result<SdfGridOutput, GpuError> {
        let ops = compile_sdf_nodes(nodes)?;
        self.evaluate_grid(ctx, &ops, origin, step, dims)
    }

    /// Evaluate a flat [`GpuSdfOp`] buffer on the GPU across `[nx, ny, nz]` (up to `256^3`).
    pub fn evaluate_grid(
        &self,
        ctx: &GpuContext,
        ops: &[GpuSdfOp],
        origin: [f32; 3],
        step: f32,
        dims: [u32; 3],
    ) -> Result<SdfGridOutput, GpuError> {
        if self.owner != ctx.id {
            return Err(GpuError::Invalid(
                "SDF evaluator belongs to a different GPU context".into(),
            ));
        }
        if ops.is_empty() {
            return Err(GpuError::Invalid("SDF op list must not be empty".into()));
        }
        if !step.is_finite() || step <= 0.0 || !origin.iter().all(|v| v.is_finite()) {
            return Err(GpuError::Invalid("invalid SDF grid origin or step".into()));
        }
        let [nx, ny, nz] = dims;
        if nx == 0 || ny == 0 || nz == 0 {
            return Err(GpuError::Invalid(
                "SDF grid dimensions must be non-zero".into(),
            ));
        }
        if nx > MAX_SDF_GRID_DIM || ny > MAX_SDF_GRID_DIM || nz > MAX_SDF_GRID_DIM {
            return Err(GpuError::Capacity(format!(
                "SDF grid dimension {dims:?} exceeds MAX_SDF_GRID_DIM ({MAX_SDF_GRID_DIM})"
            )));
        }

        let slice_bytes = (nx as u64) * (ny as u64) * 4;
        let max_binding = ctx.limits().max_storage_buffer_binding_size;
        let max_slices = (max_binding / slice_bytes.max(4)).max(1).min(nz as u64) as u32;
        let total_voxels = (nx as usize) * (ny as usize) * (nz as usize);
        let mut values = Vec::with_capacity(total_voxels);

        let ops_buf = ctx.init(bytemuck::cast_slice(ops), "sdf_ops");

        let mut z_offset = 0u32;
        while z_offset < nz {
            let nz_band = (nz - z_offset).min(max_slices);
            let band_voxels = (nx as usize) * (ny as usize) * (nz_band as usize);
            let out_bytes = ctx.bytes(band_voxels, 4)?;
            let params = GpuSdfGridParams {
                origin_step: [origin[0], origin[1], origin[2], step],
                dims_count: [nx, ny, nz_band, ops.len() as u32],
                band_info: [z_offset, nz, 0, 0],
            };

            let scopes = crate::error_scopes(&ctx.device);
            let params_buf = ctx.init_uniform(bytemuck::bytes_of(&params), "sdf_params");
            let out_buf = ctx.allocate(out_bytes, "sdf_field_out");
            let bind_group = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("sdf grid bind group"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: params_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: ops_buf.as_entire_binding(),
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
                    label: Some("eval_sdf_grid"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.dispatch_workgroups(nx.div_ceil(4), ny.div_ceil(4), nz_band.div_ceil(4));
            }
            ctx.queue.submit([encoder.finish()]);
            pollster::block_on(crate::finish_scopes(scopes))?;

            let raw = ctx.read(&out_buf, out_bytes)?;
            for chunk in raw.as_chunks::<4>().0.iter().take(band_voxels) {
                values.push(f32::from_le_bytes(*chunk));
            }
            z_offset += nz_band;
        }

        Ok(SdfGridOutput {
            dims,
            origin,
            step,
            values,
        })
    }
}

/// Separate explicit CPU reference evaluator for differential parity verification against GPU.
/// Never invoked as a fallback from [`GpuSdfEvaluator`].
pub fn cpu_eval_sdf_ops(ops: &[GpuSdfOp], origin: [f32; 3], step: f32, dims: [u32; 3]) -> Vec<f32> {
    fn smin(a: f64, b: f64, k: f64) -> f64 {
        if k <= 1e-7 {
            return a.min(b);
        }
        let h = (k - (a - b).abs()).max(0.0) / k;
        a.min(b) - h * h * h * k * (1.0 / 6.0)
    }
    fn smax(a: f64, b: f64, k: f64) -> f64 {
        -smin(-a, -b, k)
    }
    fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
        a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
    }
    fn len(v: [f64; 3]) -> f64 {
        dot(v, v).sqrt()
    }
    fn eval_prim(op: &GpuSdfOp, p: [f64; 3]) -> f64 {
        let p0 = op.p0.map(f64::from);
        let p1 = op.p1.map(f64::from);
        let p2 = op.p2.map(f64::from);
        let r0 = [
            f64::from(op.rot0[0]),
            f64::from(op.rot0[1]),
            f64::from(op.rot0[2]),
        ];
        let r1 = [
            f64::from(op.rot1[0]),
            f64::from(op.rot1[1]),
            f64::from(op.rot1[2]),
        ];
        let r2 = [
            f64::from(op.rot2[0]),
            f64::from(op.rot2[1]),
            f64::from(op.rot2[2]),
        ];
        match op.header[0] {
            SDF_KIND_SPHERE => len([p[0] - p0[0], p[1] - p0[1], p[2] - p0[2]]) - p0[3],
            SDF_KIND_CAPSULE => {
                let submode = (op.header[2] >> 1) & 3;
                if submode == 0 {
                    let pa = [p[0] - p0[0], p[1] - p0[1], p[2] - p0[2]];
                    let ba = [p1[0], p1[1], p1[2]];
                    let h = (dot(pa, ba) * p2[0]).clamp(0.0, 1.0);
                    len([pa[0] - ba[0] * h, pa[1] - ba[1] * h, pa[2] - ba[2] * h]) - p0[3]
                } else if submode == 1 {
                    let d0 = len([p[0] - p0[0], p[1] - p0[1], p[2] - p0[2]]) - p0[3];
                    let d1 = len([p[0] - p1[0], p[1] - p1[1], p[2] - p1[2]]) - p1[3];
                    d0.min(d1)
                } else {
                    let pa = [p[0] - p0[0], p[1] - p0[1], p[2] - p0[2]];
                    let ba = [p1[0], p1[1], p1[2]];
                    let l2 = p2[0];
                    let il2 = p2[1];
                    let rr = p2[2];
                    let a2 = p2[3];
                    let k_coeff = f64::from(op.rot0[3]);
                    let y = dot(pa, ba);
                    let z = y - l2;
                    let q = [
                        pa[0] * l2 - ba[0] * y,
                        pa[1] * l2 - ba[1] * y,
                        pa[2] * l2 - ba[2] * y,
                    ];
                    let x2 = dot(q, q);
                    let y2 = y * y * l2;
                    let z2 = z * z * l2;
                    let k = k_coeff * x2;
                    if z.signum() * a2 * z2 > k {
                        (x2 + z2).sqrt() * il2 - p1[3]
                    } else if y.signum() * a2 * y2 < k {
                        (x2 + y2).sqrt() * il2 - p0[3]
                    } else {
                        ((x2 * a2 * il2).max(0.0).sqrt() + y * rr) * il2 - p0[3]
                    }
                }
            }
            SDF_KIND_ROUNDED_BOX => {
                let d0 = [p[0] - p0[0], p[1] - p0[1], p[2] - p0[2]];
                let q = [dot(r0, d0), dot(r1, d0), dot(r2, d0)];
                let d = [q[0].abs() - p1[0], q[1].abs() - p1[1], q[2].abs() - p1[2]];
                let outside = len([d[0].max(0.0), d[1].max(0.0), d[2].max(0.0)]);
                let inside = d[0].max(d[1]).max(d[2]).min(0.0);
                outside + inside - p1[3]
            }
            SDF_KIND_ELLIPSOID => {
                let d0 = [p[0] - p0[0], p[1] - p0[1], p[2] - p0[2]];
                let q = [dot(r0, d0), dot(r1, d0), dot(r2, d0)];
                let k0 = len([q[0] * p1[0], q[1] * p1[1], q[2] * p1[2]]);
                if k0 <= 1e-7 {
                    return -p1[3];
                }
                let k1 = len([q[0] * p2[0], q[1] * p2[1], q[2] * p2[2]]);
                k0 * (k0 - 1.0) / k1.max(1e-12)
            }
            SDF_KIND_TORUS => {
                let d = [p[0] - p0[0], p[1] - p0[1], p[2] - p0[2]];
                let axis = [p1[0], p1[1], p1[2]];
                let z = dot(d, axis);
                let r_xy = (dot(d, d) - z * z).max(0.0).sqrt();
                let qx = r_xy - p0[3];
                (qx * qx + z * z).sqrt() - p1[3]
            }
            _ => {
                let d = [p[0] - p0[0], p[1] - p0[1], p[2] - p0[2]];
                let axis = [p1[0], p1[1], p1[2]];
                let z = dot(d, axis);
                let r_xy = (dot(d, d) - z * z).max(0.0).sqrt();
                let dx = r_xy - p0[3];
                let dy = z.abs() - p1[3];
                let outside = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt();
                let inside = dx.max(dy).min(0.0);
                outside + inside
            }
        }
    }

    let [nx, ny, nz] = dims;
    let mut out = vec![0.0f32; (nx as usize) * (ny as usize) * (nz as usize)];
    for z in 0..nz {
        for y in 0..ny {
            for x in 0..nx {
                let p = [
                    f64::from(origin[0]) + f64::from(x) * f64::from(step),
                    f64::from(origin[1]) + f64::from(y) * f64::from(step),
                    f64::from(origin[2]) + f64::from(z) * f64::from(step),
                ];
                let mut acc = 1.0e30_f64;
                let mut init = false;
                for op in ops {
                    let k = f64::from(f32::from_bits(op.header[3]));
                    let mut d = eval_prim(op, p);
                    if (op.header[2] & SDF_FLAG_MIRROR_X) != 0 {
                        let dm = eval_prim(op, [-p[0], p[1], p[2]]);
                        d = smin(d, dm, k);
                    }
                    if !init {
                        acc = d;
                        init = true;
                    } else {
                        acc = match op.header[1] {
                            SDF_OP_UNION => smin(acc, d, k),
                            SDF_OP_SUBTRACT => smax(acc, -d, k),
                            _ => smax(acc, d, k),
                        };
                    }
                }
                let idx = x as usize + (nx as usize) * (y as usize + (ny as usize) * z as usize);
                out[idx] = acc as f32;
            }
        }
    }
    out
}
