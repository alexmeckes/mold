#![forbid(unsafe_code)]
//! Experimental indexed-triangle GPU edge splits with immutable full-copy candidates.
use mesh_core::{Mesh, SplitRequest};
pub mod ao_compute;
pub mod bcn_gpu;
pub mod branches;
pub mod high_to_low_gpu;
pub mod layouts;
pub mod material_graph_gpu;
pub mod modeling;
pub mod pbr_compute;
pub mod pbr_renderer;
mod precise;
pub mod profiling;
pub mod sdf_compute;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    mpsc,
};
fn error_scopes(device: &wgpu::Device) -> [wgpu::ErrorScopeGuard; 3] {
    [
        wgpu::ErrorFilter::OutOfMemory,
        wgpu::ErrorFilter::Internal,
        wgpu::ErrorFilter::Validation,
    ]
    .map(|f| device.push_error_scope(f))
}
async fn finish_scopes(scopes: [wgpu::ErrorScopeGuard; 3]) -> Result<(), GpuError> {
    let mut error = None;
    for scope in scopes.into_iter().rev() {
        if let Some(e) = scope.pop().await {
            error = Some(e.to_string());
        }
    }
    error.map_or(Ok(()), |e| Err(GpuError::Device(e)))
}
pub const SPLIT_SHADER_SOURCE: &str = include_str!("split.wgsl");
pub const SDF_GRID_SHADER_SOURCE: &str = include_str!("shaders/sdf_grid.wgsl");
pub const BVH_AO_SHADER_SOURCE: &str = include_str!("shaders/bvh_ao_bake.wgsl");
pub const PBR_SYNTH_SHADER_SOURCE: &str = include_str!("shaders/pbr_synth.wgsl");
pub const MATERIAL_GRAPH_SHADER_SOURCE: &str = include_str!("shaders/material_graph.wgsl");
pub const HIGH_TO_LOW_BAKE_SHADER_SOURCE: &str = include_str!("shaders/high_to_low_bake.wgsl");
pub const BCN_ENCODE_SHADER_SOURCE: &str = include_str!("shaders/bcn_encode.wgsl");
pub const PBR_PREVIEW_SHADER_SOURCE: &str = include_str!("shaders/pbr_preview.wgsl");

#[derive(Debug, thiserror::Error)]
pub enum GpuError {
    #[error("no hardware GPU adapter available: {0}")]
    NoAdapter(String),
    #[error("model validation failed: {0}")]
    Model(#[source] mesh_model::ModelError),
    #[error("GPU unavailable or failed: {0}")]
    Device(String),
    #[error("invalid mesh or request: {0}")]
    Invalid(String),
    #[error("GPU capacity exceeded: {0}")]
    Capacity(String),
}
pub struct GpuContext {
    device: wgpu::Device,
    queue: wgpu::Queue,
    info: wgpu::AdapterInfo,
    layout: wgpu::BindGroupLayout,
    pipelines: [wgpu::ComputePipeline; 4],
    id: u64,
    timestamp_status: profiling::TimestampStatus,
    residual_pipeline: std::sync::Mutex<Option<precise::ResidualPipeline>>,
}
#[derive(Clone)]
pub struct GpuMesh {
    positions: wgpu::Buffer,
    triangles: wgpu::Buffer,
    uvs: wgpu::Buffer,
    vertices: usize,
    faces: usize,
    owner: u64,
}
impl GpuMesh {
    pub fn vertex_count(&self) -> usize {
        self.vertices
    }
    pub fn triangle_count(&self) -> usize {
        self.faces
    }
    pub fn resident_bytes(&self) -> u64 {
        self.positions.size() + self.triangles.size() + self.uvs.size()
    }
}
impl GpuContext {
    pub fn new() -> Result<Self, GpuError> {
        Self::new_with_profiling(false)
    }
    pub fn new_with_profiling(enabled: bool) -> Result<Self, GpuError> {
        pollster::block_on(Self::create(enabled))
    }
    pub fn timestamp_status(&self) -> profiling::TimestampStatus {
        self.timestamp_status
    }
    async fn create(profiling_enabled: bool) -> Result<Self, GpuError> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions::default())
            .await
            .map_err(|e| GpuError::NoAdapter(e.to_string()))?;
        let adapter_limits = adapter.limits();
        let limits = wgpu::Limits {
            max_storage_buffers_per_shader_stage: 10,
            max_storage_buffer_binding_size: adapter_limits
                .max_storage_buffer_binding_size
                .min(256 * 1024 * 1024),
            max_buffer_size: adapter_limits.max_buffer_size.min(256 * 1024 * 1024),
            ..Default::default()
        };
        let timestamp_supported = adapter.features().contains(wgpu::Features::TIMESTAMP_QUERY);
        let timestamp_status = if !profiling_enabled {
            profiling::TimestampStatus::Disabled
        } else if timestamp_supported {
            profiling::TimestampStatus::Available
        } else {
            profiling::TimestampStatus::Unsupported
        };
        let required_features = if timestamp_status == profiling::TimestampStatus::Available {
            wgpu::Features::TIMESTAMP_QUERY
        } else {
            wgpu::Features::empty()
        };
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("mesh topology"),
                required_limits: limits,
                required_features,
                ..Default::default()
            })
            .await
            .map_err(|e| GpuError::Device(e.to_string()))?;
        let scope_guards = error_scopes(&device);
        let entries: Vec<_> = (0..10)
            .map(|binding| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage {
                        read_only: binding < 4,
                    },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            })
            .collect();
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("topology storage"),
            entries: &entries,
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("edge split WGSL"),
            source: wgpu::ShaderSource::Wgsl(SPLIT_SHADER_SOURCE.into()),
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipelines = ["count", "scan", "build", "verify"].map(|entry| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(&pl),
                module: &shader,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        });
        finish_scopes(scope_guards).await?;
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Ok(Self {
            device,
            queue,
            info: adapter.get_info(),
            layout,
            pipelines,
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            timestamp_status,
            residual_pipeline: std::sync::Mutex::new(None),
        })
    }
    pub fn adapter_info(&self) -> &wgpu::AdapterInfo {
        &self.info
    }
    pub fn limits(&self) -> wgpu::Limits {
        self.device.limits()
    }
    pub fn device_limits(&self) -> wgpu::Limits {
        self.device.limits()
    }
    fn bytes(&self, items: usize, stride: usize) -> Result<u64, GpuError> {
        let n = items
            .checked_mul(stride)
            .and_then(|n| u64::try_from(n).ok())
            .ok_or_else(|| GpuError::Capacity("size arithmetic overflow".into()))?
            .max(4);
        if n > self.device.limits().max_storage_buffer_binding_size
            || n > self.device.limits().max_buffer_size
        {
            return Err(GpuError::Capacity(format!(
                "buffer of {n} bytes exceeds device limits"
            )));
        }
        Ok(n)
    }
    fn allocate(&self, n: u64, label: &str) -> wgpu::Buffer {
        self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: n,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_SRC
                | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }
    fn init(&self, data: &[u8], label: &str) -> wgpu::Buffer {
        let buffer = self.allocate((data.len() as u64).max(4), label);
        if !data.is_empty() {
            self.queue.write_buffer(&buffer, 0, data);
        }
        buffer
    }
    pub(crate) fn init_uniform(&self, data: &[u8], label: &str) -> wgpu::Buffer {
        let size = (data.len() as u64).max(16);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        if !data.is_empty() {
            self.queue.write_buffer(&buffer, 0, data);
        }
        buffer
    }
    pub fn upload(&self, mesh: &Mesh) -> Result<GpuMesh, GpuError> {
        mesh_core::validate_mesh(mesh).map_err(|e| GpuError::Invalid(e.to_string()))?;
        self.bytes(mesh.positions.len(), 12)?;
        self.bytes(mesh.triangles.len(), 24)?;
        let scopes = error_scopes(&self.device);
        let mesh = GpuMesh {
            positions: self.init(bytemuck::cast_slice(&mesh.positions), "positions"),
            triangles: self.init(bytemuck::cast_slice(&mesh.triangles), "triangles"),
            uvs: self.init(bytemuck::cast_slice(&mesh.corner_uvs), "corner UVs"),
            vertices: mesh.positions.len(),
            faces: mesh.triangles.len(),
            owner: self.id,
        };
        pollster::block_on(finish_scopes(scopes))?;
        Ok(mesh)
    }
    fn check_owner(&self, m: &GpuMesh) -> Result<(), GpuError> {
        if m.owner != self.id {
            Err(GpuError::Invalid(
                "mesh belongs to a different GPU context".into(),
            ))
        } else {
            Ok(())
        }
    }
    fn read(&self, buffer: &wgpu::Buffer, bytes: u64) -> Result<Vec<u8>, GpuError> {
        if bytes == 0 {
            return Ok(vec![]);
        }
        let scopes = error_scopes(&self.device);
        let staging = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("explicit readback"),
            size: bytes,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(buffer, 0, &staging, 0, bytes);
        self.queue.submit([encoder.finish()]);
        pollster::block_on(finish_scopes(scopes))?;
        let (tx, rx) = mpsc::channel();
        staging.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| GpuError::Device(e.to_string()))?;
        rx.recv()
            .map_err(|e| GpuError::Device(e.to_string()))?
            .map_err(|e| GpuError::Device(e.to_string()))?;
        let data = staging
            .slice(..)
            .get_mapped_range()
            .map_err(|e| GpuError::Device(e.to_string()))?
            .to_vec();
        staging.unmap();
        Ok(data)
    }
    pub fn download(&self, m: &GpuMesh) -> Result<Mesh, GpuError> {
        self.check_owner(m)?;
        fn decode<const N: usize>(bytes: Vec<u8>) -> Vec<[f32; N]> {
            bytes
                .as_chunks::<4>()
                .0
                .as_chunks::<N>()
                .0
                .iter()
                .map(|c| std::array::from_fn(|i| f32::from_le_bytes(c[i])))
                .collect()
        }
        let positions = decode::<3>(self.read(&m.positions, (m.vertices * 12) as u64)?);
        let tri = self.read(&m.triangles, (m.faces * 12) as u64)?;
        let triangles = tri
            .as_chunks::<12>()
            .0
            .iter()
            .map(|c| {
                std::array::from_fn(|i| u32::from_le_bytes(c[i * 4..i * 4 + 4].try_into().unwrap()))
            })
            .collect();
        let corner_uvs = decode::<6>(self.read(&m.uvs, (m.faces * 24) as u64)?)
            .into_iter()
            .map(|a| [[a[0], a[1]], [a[2], a[3]], [a[4], a[5]]])
            .collect();
        Ok(Mesh {
            positions,
            triangles,
            corner_uvs,
        })
    }
    pub fn split_edges(&self, m: &GpuMesh, requests: &[SplitRequest]) -> Result<GpuMesh, GpuError> {
        self.check_owner(m)?;
        if requests.is_empty() {
            return Ok(m.clone());
        }
        // This baseline searches every face for every request; bound its work explicitly.
        if requests.len() > 4096
            || m.faces
                .checked_mul(requests.len())
                .is_none_or(|n| n > 100_000_000)
        {
            return Err(GpuError::Capacity(
                "baseline supports <=4096 requests and <=100M face/request comparisons".into(),
            ));
        }
        let nv = m
            .vertices
            .checked_add(requests.len())
            .filter(|n| *n <= u32::MAX as usize)
            .ok_or_else(|| GpuError::Capacity("vertex count".into()))?;
        let cap = m
            .faces
            .checked_add(requests.len() * 2)
            .filter(|n| *n <= u32::MAX as usize)
            .ok_or_else(|| GpuError::Capacity("face count".into()))?;
        let sizes = [
            self.bytes(nv, 12)?,
            self.bytes(cap, 12)?,
            self.bytes(cap, 24)?,
        ];
        let mut seen = std::collections::BTreeSet::new();
        let mut words = vec![m.vertices as u32, m.faces as u32, requests.len() as u32, 0];
        for r in requests {
            if !r.t.is_finite()
                || r.t <= 0.0
                || r.t >= 1.0
                || r.edge[0] == r.edge[1]
                || r.edge.iter().any(|&v| v as usize >= m.vertices)
            {
                return Err(GpuError::Invalid("invalid split endpoints or t".into()));
            }
            let key = (r.edge[0].min(r.edge[1]), r.edge[0].max(r.edge[1]));
            if !seen.insert(key) {
                return Err(GpuError::Invalid("duplicate split edge".into()));
            }
            words.extend([r.edge[0], r.edge[1], r.t.to_bits(), 0]);
        }
        let work = nv.max(cap).max(requests.len()).div_ceil(64);
        if work > self.device.limits().max_compute_workgroups_per_dimension as usize {
            return Err(GpuError::Capacity("dispatch dimension".into()));
        }
        let scope_guards = error_scopes(&self.device);
        let selections = self.allocate(self.bytes(m.faces, 8)?, "face selections");
        let offsets = self.allocate(self.bytes(m.faces, 4)?, "face prefix");
        let status = self.allocate(self.bytes(requests.len() + 2, 4)?, "validation status");
        let req = self.init(bytemuck::cast_slice(&words), "requests");
        let candidate = GpuMesh {
            positions: self.allocate(sizes[0], "candidate positions"),
            triangles: self.allocate(sizes[1], "candidate triangles"),
            uvs: self.allocate(sizes[2], "candidate UVs"),
            vertices: nv,
            faces: 0,
            owner: self.id,
        };
        let buffers = [
            &m.positions,
            &m.triangles,
            &m.uvs,
            &req,
            &selections,
            &offsets,
            &status,
            &candidate.positions,
            &candidate.triangles,
            &candidate.uvs,
        ];
        let entries: Vec<_> = buffers
            .iter()
            .enumerate()
            .map(|(i, b)| wgpu::BindGroupEntry {
                binding: i as u32,
                resource: b.as_entire_binding(),
            })
            .collect();
        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("private candidate"),
            layout: &self.layout,
            entries: &entries,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        if m.vertices > 0 {
            encoder.copy_buffer_to_buffer(
                &m.positions,
                0,
                &candidate.positions,
                0,
                (m.vertices * 12) as u64,
            );
        }
        if m.faces > 0 {
            encoder.copy_buffer_to_buffer(
                &m.triangles,
                0,
                &candidate.triangles,
                0,
                (m.faces * 12) as u64,
            );
            encoder.copy_buffer_to_buffer(&m.uvs, 0, &candidate.uvs, 0, (m.faces * 24) as u64);
        }
        for (i, &groups) in [
            m.faces.div_ceil(64) as u32,
            1,
            work as u32,
            cap.max(nv).div_ceil(64) as u32,
        ]
        .iter()
        .enumerate()
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some(["count", "scan", "build", "verify"][i]),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipelines[i]);
            pass.set_bind_group(0, &bind, &[]);
            pass.dispatch_workgroups(groups.max(1), 1, 1);
        }
        self.queue.submit([encoder.finish()]);
        pollster::block_on(finish_scopes(scope_guards))?;
        let bytes = self.read(&status, 8)?;
        let flags = u32::from_le_bytes(bytes[0..4].try_into().unwrap());
        let extra = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
        if flags != 0 {
            return Err(GpuError::Invalid(format!(
                "device rejected candidate (flags {flags}: conflict=1, missing edge=2, nonmanifold edge=4, unsupported/invalid numeric result=8)"
            )));
        }
        Ok(GpuMesh {
            faces: m.faces + extra,
            ..candidate
        })
    }
}
