//! Batched dependent branches with immutable base data and copy-on-write face patches.
use crate::profiling::{DeviceProfile, TimestampProfiler, TimestampStatus};
use crate::{GpuContext, GpuError};
use mesh_core::{Mesh, PreparedValidation, ScorePolicy, SplitRequest, ValidationMode};
use std::sync::{Arc, Mutex};
use std::time::Instant;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BranchMode {
    DenseCopy,
    SharedPatches,
}
/// Candidate incidence search strategy; both use identical mutation and selection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BranchLookup {
    FaceScan,
    #[default]
    IndexedIncidence,
}
/// Mutation scheduling is independent of resource reuse and scoring policy.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BranchSchedule {
    #[default]
    FixedFour,
    ActiveSteps,
}
/// Optional diagnostic fence separates assembly completion from readback.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WinnerTiming {
    #[default]
    Normal,
    Separated,
}
#[derive(Debug, Clone, Default)]
pub struct BranchStats {
    pub host_wall_ms: f64,
    pub reused_workspace: bool,
    pub device_profile: Option<DeviceProfile>,
    pub profiling_buffer_bytes: u64,
    pub buffer_allocations: u32,
    pub bind_group_creations: u32,
    pub encoder_creations: u32,
    pub submissions: u32,
    pub compute_passes: u32,
    pub schedule: BranchSchedule,
    pub mutation_rounds: u32,
    pub dispatches: u32,
    pub upload_bytes: u64,
    pub score_selection_ms: f64,
    pub score_policy: ScorePolicy,
    /// Subset of base_bytes: prepared immutable centroids.
    pub centroid_bytes: u64,
    /// Target weights, tile partials and branch scores; included in work_bytes.
    pub scoring_work_bytes: u64,
    /// Dispatched face lanes, including zero-padded/ineligible lanes.
    pub scoring_dispatch_lanes: u64,
    pub scoring_face_capacity: u64,
    pub compact_readback_bytes: u64,
    pub validation_calls: u32,
    pub full_validation_calls: u32,
    pub region_validation_calls: u32,
    pub validation_discovery_ms: f64,
    pub validation_local_ms: f64,
    pub validation_fallback_ms: f64,
    pub validation_changed_faces: usize,
    pub validation_affected_vertices: usize,
    pub materialization_calls: u32,
    pub status_readback_bytes: u64,
    pub materialize_ms: f64,
    pub materialize_submit_ms: f64,
    pub materialize_wait_ms: f64,
    pub geometry_readback_ms: f64,
    pub mesh_decode_ms: f64,
    pub validation_ms: f64,
    pub validation_mode: ValidationMode,
    pub materialize_fenced: bool,
    pub geometry_readback_bytes: u64,
    pub base_bytes: u64,
    /// Subset of base_bytes occupied by the immutable edge index.
    pub index_bytes: u64,
    pub lookup: BranchLookup,
    pub private_bytes: u64,
    pub work_bytes: u64,
    pub output_bytes: u64,
    pub peak_bytes: u64,
    pub logical_bytes: u64,
}
pub struct BranchEngine {
    validation: Arc<PreparedValidation>,
    base: wgpu::Buffer,
    nv: usize,
    nf: usize,
    patch_size: usize,
    index_count: u32,
    owner: u64,
    layout: wgpu::BindGroupLayout,
    pipes: Vec<wgpu::ComputePipeline>,
}
pub struct Batch {
    profiler: Option<Arc<Mutex<TimestampProfiler>>>,
    reuse: Option<ReuseDownload>,
    scoring: wgpu::Buffer,
    validation: Arc<PreparedValidation>,
    base: wgpu::Buffer,
    config: wgpu::Buffer,
    private: wgpu::Buffer,
    status: wgpu::Buffer,
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::ComputePipeline,
    pub statuses: Vec<u32>,
    pub stats: BranchStats,
    n: usize,
    nv: usize,
    counts: Vec<(usize, usize)>,
    vc: usize,
    fc: usize,
    owner: u64,
    selection: wgpu::Buffer,
}
impl BranchEngine {
    /// Logical host-side cache payload; excludes container overhead/spare capacity
    /// and is not included in the GPU buffer peak estimate.
    pub fn validation_cache_estimated_bytes(&self) -> u64 {
        self.validation.estimated_bytes()
    }
    pub fn index_bytes(&self) -> u64 {
        self.index_count as u64 * 16
    }
    pub fn centroid_bytes(&self) -> u64 {
        self.nf as u64 * 12
    }
    pub fn base_bytes(&self) -> u64 {
        self.base.size()
    }
    pub fn new(ctx: &GpuContext, mesh: &Mesh, patch_size: usize) -> Result<Self, GpuError> {
        let validation =
            Arc::new(PreparedValidation::new(mesh).map_err(|e| GpuError::Invalid(e.to_string()))?);
        if !(1..=256).contains(&patch_size) {
            return Err(GpuError::Capacity("patch size must be 1..256".into()));
        }
        let mut words = Vec::new();
        for p in &mesh.positions {
            words.extend(p.map(f32::to_bits));
        }
        for (t, u) in mesh.triangles.iter().zip(&mesh.corner_uvs) {
            words.extend(t);
            words.extend(u.iter().flatten().map(|x| x.to_bits()));
        }
        // Sorted immutable incidence is built once, like PreparedCpu's base map.
        let mut edges = std::collections::BTreeMap::<(u32, u32), Vec<u32>>::new();
        for (f, triangle) in mesh.triangles.iter().enumerate() {
            for k in 0..3 {
                let a = triangle[k];
                let b = triangle[(k + 1) % 3];
                edges
                    .entry((a.min(b), a.max(b)))
                    .or_default()
                    .push(f as u32);
            }
        }
        let index_count = u32::try_from(edges.len())
            .map_err(|_| GpuError::Capacity("edge index count".into()))?;
        for ((a, b), faces) in edges {
            words.extend([a, b, faces[0], faces.get(1).copied().unwrap_or(u32::MAX)]);
        }
        for t in &mesh.triangles {
            words.extend(
                mesh_core::scoring::score_centroid(t.map(|v| mesh.positions[v as usize]))
                    .map(f32::to_bits),
            );
        }
        ctx.bytes(words.len(), 4)?;
        let scopes = crate::error_scopes(&ctx.device);
        let entries: Vec<_> = (0..6)
            .map(|binding| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage {
                        read_only: binding < 2,
                    },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            })
            .collect();
        let layout = ctx
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: None,
                entries: &entries,
            });
        let shader = ctx
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("parallel branches"),
                source: wgpu::ShaderSource::Wgsl(include_str!("branch.wgsl").into()),
            });
        let pl = ctx
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            });
        let pipes: Vec<_> = [
            "initialize",
            "search",
            "build",
            "advance",
            "materialize",
            "select_winner",
            "materialize_winner",
            "search_indexed",
            "prepare_target",
            "score_tiles",
            "select_brush",
            "reduce_brush",
        ]
        .iter()
        .map(|e| {
            ctx.device
                .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                    label: Some(e),
                    layout: Some(&pl),
                    module: &shader,
                    entry_point: Some(e),
                    compilation_options: Default::default(),
                    cache: None,
                })
        })
        .collect();
        let base = ctx.init(bytemuck::cast_slice(&words), "immutable branch base");
        ctx.queue.submit([]);
        ctx.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| GpuError::Device(e.to_string()))?;
        pollster::block_on(crate::finish_scopes(scopes))?;
        Ok(Self {
            validation,
            base,
            layout,
            pipes,
            nv: mesh.positions.len(),
            nf: mesh.triangles.len(),
            patch_size,
            index_count,
            owner: ctx.id,
        })
    }
    pub fn evaluate(
        &self,
        ctx: &GpuContext,
        mode: BranchMode,
        requests: &[Vec<SplitRequest>],
    ) -> Result<Batch, GpuError> {
        self.evaluate_with_lookup(ctx, mode, BranchLookup::IndexedIncidence, requests)
    }
    pub fn evaluate_with_lookup(
        &self,
        ctx: &GpuContext,
        mode: BranchMode,
        lookup: BranchLookup,
        requests: &[Vec<SplitRequest>],
    ) -> Result<Batch, GpuError> {
        self.evaluate_internal(
            ctx,
            mode,
            lookup,
            requests,
            None,
            ScorePolicy::LatestVertexDistance,
            None,
            BranchSchedule::FixedFour,
        )
    }
    #[allow(clippy::too_many_arguments)] // Internal fresh/reuse paths share one execution implementation.
    fn evaluate_internal(
        &self,
        ctx: &GpuContext,
        mode: BranchMode,
        lookup: BranchLookup,
        requests: &[Vec<SplitRequest>],
        target: Option<[f32; 3]>,
        policy: ScorePolicy,
        reuse: Option<&mut WinnerWorkspace>,
        schedule: BranchSchedule,
    ) -> Result<Batch, GpuError> {
        if self.owner != ctx.id {
            return Err(GpuError::Invalid("different GPU context".into()));
        }
        let started = Instant::now();
        let n = requests.len();
        if n == 0 || n > 128 || requests.iter().any(|r| r.len() > 4) {
            return Err(GpuError::Capacity(
                "1..128 branches and <=4 dependent steps".into(),
            ));
        }
        let rounds = match schedule {
            BranchSchedule::FixedFour => 4,
            BranchSchedule::ActiveSteps => requests.iter().map(Vec::len).max().unwrap_or(0),
        };
        let nv = self.nv;
        let nf = self.nf;
        let ps = self.patch_size;
        let slots = if mode == BranchMode::DenseCopy {
            nf.div_ceil(ps)
        } else {
            8
        };
        let stride = slots + slots * ps * 9 + 8 * 9 + 12 + 9;
        let vc = nv + 4;
        let fc = nf + 8;
        let mut c = vec![
            nv as u32,
            nf as u32,
            n as u32,
            ps as u32,
            slots as u32,
            stride as u32,
            if mode == BranchMode::DenseCopy { 1 } else { 0 },
            self.index_count,
        ];
        for rs in requests {
            c.push(rs.len() as u32);
            for j in 0..4 {
                let r = rs.get(j).copied().unwrap_or(SplitRequest {
                    edge: [0, 0],
                    t: 0.5,
                });
                c.extend([r.edge[0], r.edge[1], r.t.to_bits()]);
            }
        }
        if let Some(t) = target {
            c.extend(t.map(f32::to_bits));
            c.extend(match policy {
                ScorePolicy::LatestVertexDistance => [0, 0],
                ScorePolicy::BrushField {
                    inverse_radius_squared,
                } => [1, inverse_radius_squared.to_bits()],
            });
        }
        let brush = target.is_some() && matches!(policy, ScorePolicy::BrushField { .. });
        let tiles = fc.div_ceil(64);
        let scoring_bytes = ctx.bytes(if brush { nf + n * tiles + n } else { 1 }, 4)?;
        ctx.bytes(c.len(), 4)?;
        let private_bytes = ctx.bytes(n * stride, 4)?;
        let work_bytes = ctx.bytes(n * 8, 4)?;
        let output_bytes = ctx.bytes(
            if target.is_some() {
                fc * 9 + vc * 3
            } else {
                n * fc * 9 + n * vc * 3
            },
            4,
        )?;
        if fc.max(vc).div_ceil(64) > ctx.limits().max_compute_workgroups_per_dimension as usize {
            return Err(GpuError::Capacity("branch dispatch dimension".into()));
        }
        let extra = if target.is_some() {
            c.len() as u64 * 4 + 4 + 48
        } else {
            4
        };
        if private_bytes
            + 2 * work_bytes
            + self.base.size()
            + scoring_bytes
            + c.len() as u64 * 4
            + 2 * output_bytes
            + extra
            + profiling_bytes_required(ctx)
            > 512 * 1024 * 1024
        {
            return Err(GpuError::Capacity(
                "512 MiB peak budget including output and staging".into(),
            ));
        }
        let scopes = crate::error_scopes(&ctx.device);
        let profiler = if let Some(w) = reuse.as_ref() {
            w.profiler.clone()
        } else {
            new_profiler(ctx)?
        };
        let profiling_bytes = profiler
            .as_ref()
            .map(|p| {
                p.lock()
                    .map(|p| p.buffer_bytes())
                    .map_err(|_| GpuError::Device("profiling lock poisoned".into()))
            })
            .transpose()?
            .unwrap_or(0);
        let reused = reuse.is_some();
        let (config, private, status, scoring, output, bind, reuse_download) = if let Some(w) =
            reuse
        {
            let selected_offset = (c.len() * 4) as u64;
            c.resize(w.config.size() as usize / 4, 0);
            ctx.queue
                .write_buffer(&w.config, 0, bytemuck::cast_slice(&c));
            let mut download = w.download.clone();
            download.selected_offset = selected_offset;
            (
                w.config.clone(),
                w.private.clone(),
                w.status.clone(),
                w.scoring.clone(),
                w.selection.clone(),
                w.evaluation_bind.clone(),
                Some(download),
            )
        } else {
            let config = ctx.init(bytemuck::cast_slice(&c), "branch configuration");
            let private = ctx.allocate(private_bytes, "branch private patches");
            let status = ctx.allocate(work_bytes, "branch statuses and incidence minima");
            let scoring = ctx.allocate(scoring_bytes, "target weights and resident tile partials");
            let output = ctx.allocate(
                if target.is_some() { 32 } else { 4 },
                "selection or unused output",
            );
            let bind = bind(
                ctx,
                &self.layout,
                [&self.base, &config, &private, &status, &output, &scoring],
            );
            (config, private, status, scoring, output, bind, None)
        };
        let layout = self.layout.clone();
        let pipes = self.pipes.clone();
        let mut enc = ctx.device.create_command_encoder(&Default::default());
        if let Some(download) = &reuse_download {
            for buffer in [&private, &status, &scoring, &output, &download.output] {
                enc.clear_buffer(buffer, 0, None);
            }
        }
        let mut profiling_guard = profiler
            .as_ref()
            .map(|p| {
                p.lock()
                    .map_err(|_| GpuError::Device("profiling lock poisoned".into()))
            })
            .transpose()?;
        let mut compute_passes = 0;
        {
            let mut run = |encoder: &mut wgpu::CommandEncoder,
                           pipeline: &wgpu::ComputePipeline,
                           x,
                           y,
                           label| {
                let result = dispatch_profiled(
                    encoder,
                    pipeline,
                    &bind,
                    x,
                    y,
                    label,
                    profiling_guard.as_deref_mut(),
                );
                if result.is_ok() {
                    compute_passes += 1;
                }
                result
            };
            let initialize_groups = if mode == BranchMode::DenseCopy {
                fc.div_ceil(64) as u32
            } else {
                1
            };
            run(
                &mut enc,
                &pipes[0],
                initialize_groups,
                n as u32,
                "initialize",
            )?;
            for _ in 0..rounds {
                match lookup {
                    BranchLookup::FaceScan => run(
                        &mut enc,
                        &pipes[1],
                        fc.div_ceil(64) as u32,
                        n as u32,
                        "incidence_search",
                    )?,
                    BranchLookup::IndexedIncidence => {
                        run(&mut enc, &pipes[7], 1, n as u32, "incidence_search")?
                    }
                }
                run(&mut enc, &pipes[2], 1, n as u32, "build")?;
                run(&mut enc, &pipes[3], 1, n as u32, "advance")?;
            }
            if brush {
                run(
                    &mut enc,
                    &pipes[8],
                    nf.div_ceil(64) as u32,
                    1,
                    "target_field",
                )?;
                run(&mut enc, &pipes[9], tiles as u32, n as u32, "score_tiles")?;
                run(&mut enc, &pipes[11], 1, n as u32, "score_reduce")?;
                run(&mut enc, &pipes[10], 1, 1, "argmin")?;
            } else if target.is_some() {
                run(&mut enc, &pipes[5], 1, 1, "score_argmin")?;
            }
        }
        drop(profiling_guard);
        ctx.queue.submit([enc.finish()]);
        pollster::block_on(crate::finish_scopes(scopes))?;
        let bytes = if target.is_some() {
            vec![]
        } else {
            ctx.read(&status, work_bytes)?
        };
        let counts = bytes
            .as_chunks::<32>()
            .0
            .iter()
            .map(|b| {
                (
                    u32::from_le_bytes(b[4..8].try_into().unwrap()) as usize,
                    u32::from_le_bytes(b[8..12].try_into().unwrap()) as usize,
                )
            })
            .collect();
        let statuses = bytes
            .as_chunks::<32>()
            .0
            .iter()
            .map(|b| u32::from_le_bytes(b[..4].try_into().unwrap()))
            .collect();
        let base_bytes = self.base.size();
        let mut stats = BranchStats {
            reused_workspace: reused,
            profiling_buffer_bytes: profiling_bytes,
            buffer_allocations: if reused {
                0
            } else {
                5 + if profiling_bytes > 0 { 2 } else { 0 }
            },
            bind_group_creations: if reused { 0 } else { 1 },
            encoder_creations: 1,
            submissions: 1,
            compute_passes,
            schedule,
            mutation_rounds: rounds as u32,
            dispatches: compute_passes,
            upload_bytes: config.size(),
            host_wall_ms: started.elapsed().as_secs_f64() * 1000.,
            status_readback_bytes: if target.is_some() { 0 } else { work_bytes },
            base_bytes,
            index_bytes: self.index_count as u64 * 16,
            lookup,
            private_bytes,
            score_policy: policy,
            centroid_bytes: self.nf as u64 * 12,
            scoring_work_bytes: scoring_bytes,
            scoring_dispatch_lanes: if brush { (n * tiles * 64) as u64 } else { 0 },
            scoring_face_capacity: if brush { (n * fc) as u64 } else { 0 },
            work_bytes: work_bytes + config.size() + scoring_bytes,
            peak_bytes: base_bytes
                + private_bytes
                + work_bytes
                + config.size()
                + scoring_bytes
                + if target.is_some() { 32 } else { work_bytes + 4 },
            logical_bytes: (n * (vc * 12 + fc * 36)) as u64,
            ..Default::default()
        };
        if let Some(download) = &reuse_download {
            stats.private_bytes = private.size();
            stats.scoring_work_bytes = scoring.size();
            stats.work_bytes = status.size() + config.size() + scoring.size();
            stats.output_bytes = download.output.size();
            stats.peak_bytes = download.peak_bytes;
        }
        stats.peak_bytes += if reused { 0 } else { profiling_bytes };
        Ok(Batch {
            profiler,
            reuse: reuse_download,
            scoring,
            validation: Arc::clone(&self.validation),
            base: self.base.clone(),
            config,
            private,
            status,
            layout,
            pipeline: pipes[4].clone(),
            statuses,
            stats,
            n,
            nv,
            counts,
            vc,
            fc,
            owner: ctx.id,
            selection: output,
        })
    }
}
fn bind(ctx: &GpuContext, l: &wgpu::BindGroupLayout, b: [&wgpu::Buffer; 6]) -> wgpu::BindGroup {
    ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: l,
        entries: &b
            .iter()
            .enumerate()
            .map(|(i, b)| wgpu::BindGroupEntry {
                binding: i as u32,
                resource: b.as_entire_binding(),
            })
            .collect::<Vec<_>>(),
    })
}
fn dispatch(
    e: &mut wgpu::CommandEncoder,
    p: &wgpu::ComputePipeline,
    b: &wgpu::BindGroup,
    x: u32,
    y: u32,
) {
    let mut pass = e.begin_compute_pass(&Default::default());
    pass.set_pipeline(p);
    pass.set_bind_group(0, b, &[]);
    pass.dispatch_workgroups(x.max(1), y, 1);
}
impl Batch {
    /// Explicit geometry materialization and exact CPU validation; only Some meshes are publishable.
    pub fn download(&mut self, ctx: &GpuContext) -> Result<Vec<Option<Mesh>>, GpuError> {
        if self.owner != ctx.id {
            return Err(GpuError::Invalid("different GPU context".into()));
        }
        let start = Instant::now();
        self.stats.validation_mode = ValidationMode::Reference;
        let stride = self.vc * 3 + self.fc * 9;
        let size = ctx.bytes(self.n * stride, 4)?;
        let scopes = crate::error_scopes(&ctx.device);
        let out = ctx.allocate(size, "materialized branch output");
        let b = bind(
            ctx,
            &self.layout,
            [
                &self.base,
                &self.config,
                &self.private,
                &self.status,
                &out,
                &self.scoring,
            ],
        );
        let mut e = ctx.device.create_command_encoder(&Default::default());
        dispatch(
            &mut e,
            &self.pipeline,
            &b,
            self.fc.max(self.vc).div_ceil(64) as u32,
            self.n as u32,
        );
        ctx.queue.submit([e.finish()]);
        pollster::block_on(crate::finish_scopes(scopes))?;
        let bytes = ctx.read(&out, size)?;
        let words: Vec<u32> = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|x| u32::from_le_bytes(*x))
            .collect();
        let mut meshes = Vec::new();
        for i in 0..self.n {
            if self.statuses[i] != 0 {
                meshes.push(None);
                continue;
            }
            let (steps, nf) = self.counts[i];
            let w = &words[i * stride..];
            let mesh = Mesh {
                positions: (0..self.nv + steps)
                    .map(|v| std::array::from_fn(|k| f32::from_bits(w[v * 3 + k])))
                    .collect(),
                triangles: (0..nf)
                    .map(|f| std::array::from_fn(|k| w[self.vc * 3 + f * 9 + k]))
                    .collect(),
                corner_uvs: (0..nf)
                    .map(|f| {
                        std::array::from_fn(|k| {
                            std::array::from_fn(|j| {
                                f32::from_bits(w[self.vc * 3 + f * 9 + 3 + k * 2 + j])
                            })
                        })
                    })
                    .collect(),
            };
            if mesh_core::validate_mesh(&mesh).is_ok() {
                meshes.push(Some(mesh));
            } else {
                self.statuses[i] |= 16;
                meshes.push(None);
            }
        }
        self.stats.materialize_ms = start.elapsed().as_secs_f64() * 1000.;
        self.stats.geometry_readback_bytes = size;
        self.stats.output_bytes = size;
        self.stats.peak_bytes = self.stats.peak_bytes.max(
            self.stats.base_bytes + self.stats.private_bytes + self.stats.work_bytes + 2 * size,
        );
        Ok(meshes)
    }
}

/// Resident candidate batch. Selection metadata stays private until consumed.
pub struct WinnerBatch {
    batch: Batch,
    pipeline: wgpu::ComputePipeline,
}
#[derive(Debug)]
pub enum WinnerOutcome {
    NoWinner {
        stats: BranchStats,
    },
    Accepted {
        branch_index: usize,
        score: f32,
        mesh: Mesh,
        stats: BranchStats,
    },
    Rejected {
        branch_index: usize,
        score: f32,
        reason: String,
        stats: BranchStats,
    },
}
impl WinnerOutcome {
    pub fn stats(&self) -> &BranchStats {
        match self {
            Self::NoWinner { stats }
            | Self::Accepted { stats, .. }
            | Self::Rejected { stats, .. } => stats,
        }
    }
    pub fn branch_index(&self) -> Option<usize> {
        match self {
            Self::NoWinner { .. } => None,
            Self::Accepted { branch_index, .. } | Self::Rejected { branch_index, .. } => {
                Some(*branch_index)
            }
        }
    }
    pub fn score(&self) -> Option<f32> {
        match self {
            Self::NoWinner { .. } => None,
            Self::Accepted { score, .. } | Self::Rejected { score, .. } => Some(*score),
        }
    }
    pub fn mesh(&self) -> Option<&Mesh> {
        match self {
            Self::Accepted { mesh, .. } => Some(mesh),
            _ => None,
        }
    }
}
impl BranchEngine {
    /// Scores the latest appended vertex and reduces the winner entirely on device.
    /// A score is provisional; only the selected mesh receives full CPU validation.
    pub fn evaluate_winner(
        &self,
        ctx: &GpuContext,
        mode: BranchMode,
        requests: &[Vec<SplitRequest>],
        target: [f32; 3],
    ) -> Result<WinnerBatch, GpuError> {
        self.evaluate_winner_with_lookup(
            ctx,
            mode,
            BranchLookup::IndexedIncidence,
            requests,
            target,
        )
    }
    pub fn evaluate_winner_with_lookup(
        &self,
        ctx: &GpuContext,
        mode: BranchMode,
        lookup: BranchLookup,
        requests: &[Vec<SplitRequest>],
        target: [f32; 3],
    ) -> Result<WinnerBatch, GpuError> {
        self.evaluate_winner_with_policy(
            ctx,
            mode,
            lookup,
            requests,
            target,
            ScorePolicy::LatestVertexDistance,
        )
    }
    pub fn evaluate_winner_with_policy(
        &self,
        ctx: &GpuContext,
        mode: BranchMode,
        lookup: BranchLookup,
        requests: &[Vec<SplitRequest>],
        target: [f32; 3],
        policy: ScorePolicy,
    ) -> Result<WinnerBatch, GpuError> {
        if !policy.is_valid() {
            return Err(GpuError::Invalid(
                "invalid scoring policy parameters".into(),
            ));
        }
        if !target.iter().all(|x| x.is_finite()) {
            return Err(GpuError::Invalid("finite scoring target required".into()));
        }
        let batch = self.evaluate_internal(
            ctx,
            mode,
            lookup,
            requests,
            Some(target),
            policy,
            None,
            BranchSchedule::FixedFour,
        )?;
        Ok(WinnerBatch {
            batch,
            pipeline: self.pipes[6].clone(),
        })
    }
}
impl WinnerBatch {
    pub fn stats(&self) -> &BranchStats {
        &self.batch.stats
    }
    /// Reads 16 bytes of selection metadata, then at most one logical output.
    pub fn download_winner(self, ctx: &GpuContext) -> Result<WinnerOutcome, GpuError> {
        self.download_winner_with_timing(ctx, WinnerTiming::Normal)
    }
    /// Host wall timings. Separated adds a diagnostic completion fence before readback.
    pub fn download_winner_with_timing(
        self,
        ctx: &GpuContext,
        timing: WinnerTiming,
    ) -> Result<WinnerOutcome, GpuError> {
        self.download_winner_with_options(ctx, timing, ValidationMode::Optimized)
    }
    /// Select validation without changing candidate eligibility or selection.
    /// ChangedRegion scans this actual decoded output against the cached validated
    /// immutable base, checks the discovered affected region, and falls back to
    /// full validation when the core validator reports an unsupported shape.
    pub fn download_winner_with_options(
        self,
        ctx: &GpuContext,
        timing: WinnerTiming,
        validation_mode: ValidationMode,
    ) -> Result<WinnerOutcome, GpuError> {
        let mut b = self.batch;
        b.stats.validation_mode = validation_mode;
        if b.owner != ctx.id {
            return Err(GpuError::Invalid("different GPU context".into()));
        }
        let selection_start = Instant::now();
        let selection = if let Some(reuse) = &b.reuse {
            read_staged(ctx, &b.selection, &reuse.selection_staging, 16)?
        } else {
            b.stats.buffer_allocations += 1;
            ctx.read(&b.selection, 16)?
        };
        b.stats.encoder_creations += 1;
        b.stats.submissions += 1;
        let word = |i: usize| u32::from_le_bytes(selection[i * 4..i * 4 + 4].try_into().unwrap());
        let index = word(0);
        b.stats.compact_readback_bytes = 16;
        b.stats.score_selection_ms =
            b.stats.host_wall_ms + selection_start.elapsed().as_secs_f64() * 1000.;
        b.stats.peak_bytes = b
            .stats
            .peak_bytes
            .max(b.stats.base_bytes + b.stats.private_bytes + b.stats.work_bytes + 32 + 16);
        if index == u32::MAX {
            if let Some(profile) = &b.profiler {
                let mut profile = profile
                    .lock()
                    .map_err(|_| GpuError::Device("profiling lock poisoned".into()))?;
                let mut encoder = ctx.device.create_command_encoder(&Default::default());
                profile.resolve(&mut encoder)?;
                ctx.queue.submit([encoder.finish()]);
                b.stats.encoder_creations += 1;
                b.stats.submissions += 1;
                b.stats.device_profile = Some(profile.collect(ctx)?);
            }
            return Ok(WinnerOutcome::NoWinner { stats: b.stats });
        }
        if index as usize >= b.n || word(2) == 0 || word(2) > 4 || word(3) as usize > b.fc {
            return Err(GpuError::Device("invalid device winner metadata".into()));
        }
        let score = f32::from_bits(word(1));
        let start = Instant::now();
        // Append explicit immutable selected branch ID to a private config copy.
        let config_size = b.config.size() + 4;
        ctx.bytes(config_size as usize, 1)?;
        let size = ctx.bytes(b.vc * 3 + b.fc * 9, 4)?;
        let scopes = crate::error_scopes(&ctx.device);
        let (config, out, bind, selected_offset) = if let Some(reuse) = &b.reuse {
            (
                b.config.clone(),
                reuse.output.clone(),
                reuse.material_bind.clone(),
                reuse.selected_offset,
            )
        } else {
            let config = ctx.allocate(config_size, "winner configuration");
            let out = ctx.allocate(size, "single winner geometry");
            let bind = bind(
                ctx,
                &b.layout,
                [&b.base, &config, &b.private, &b.status, &out, &b.scoring],
            );
            b.stats.buffer_allocations += 2;
            b.stats.bind_group_creations += 1;
            (config, out, bind, b.config.size())
        };
        let mut enc = ctx.device.create_command_encoder(&Default::default());
        if b.reuse.is_none() {
            enc.copy_buffer_to_buffer(&b.config, 0, &config, 0, b.config.size());
        }
        ctx.queue
            .write_buffer(&config, selected_offset, bytemuck::bytes_of(&index));
        b.stats.upload_bytes += 4;
        b.stats.encoder_creations += 1;
        b.stats.submissions += 1;
        {
            let mut guard = b
                .profiler
                .as_ref()
                .map(|p| {
                    p.lock()
                        .map_err(|_| GpuError::Device("profiling lock poisoned".into()))
                })
                .transpose()?;
            b.stats.compute_passes += 1;
            b.stats.dispatches += 1;
            dispatch_profiled(
                &mut enc,
                &self.pipeline,
                &bind,
                b.fc.max(b.vc).div_ceil(64) as u32,
                1,
                "materialize",
                guard.as_deref_mut(),
            )?;
            if let Some(profile) = guard.as_deref_mut() {
                profile.resolve(&mut enc)?;
            }
        }
        ctx.queue.submit([enc.finish()]);
        pollster::block_on(crate::finish_scopes(scopes))?;
        b.stats.materialize_submit_ms = start.elapsed().as_secs_f64() * 1000.;
        if timing == WinnerTiming::Separated {
            let wait_start = Instant::now();
            ctx.device
                .poll(wgpu::PollType::wait_indefinitely())
                .map_err(|e| GpuError::Device(e.to_string()))?;
            b.stats.materialize_wait_ms = wait_start.elapsed().as_secs_f64() * 1000.;
            b.stats.materialize_fenced = true;
        }
        let read_start = Instant::now();
        let bytes = if let Some(reuse) = &b.reuse {
            read_staged(ctx, &out, &reuse.geometry_staging, size)?
        } else {
            b.stats.buffer_allocations += 1;
            ctx.read(&out, size)?
        };
        b.stats.encoder_creations += 1;
        b.stats.submissions += 1;
        b.stats.geometry_readback_ms = read_start.elapsed().as_secs_f64() * 1000.;
        if let Some(profile) = &b.profiler {
            b.stats.device_profile = Some(
                profile
                    .lock()
                    .map_err(|_| GpuError::Device("profiling lock poisoned".into()))?
                    .collect(ctx)?,
            );
        }
        let decode_start = Instant::now();
        let w: Vec<u32> = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|x| u32::from_le_bytes(*x))
            .collect();
        let mesh = Mesh {
            positions: (0..b.nv + word(2) as usize)
                .map(|v| std::array::from_fn(|k| f32::from_bits(w[v * 3 + k])))
                .collect(),
            triangles: (0..word(3) as usize)
                .map(|f| std::array::from_fn(|k| w[b.vc * 3 + f * 9 + k]))
                .collect(),
            corner_uvs: (0..word(3) as usize)
                .map(|f| {
                    std::array::from_fn(|k| {
                        std::array::from_fn(|j| f32::from_bits(w[b.vc * 3 + f * 9 + 3 + k * 2 + j]))
                    })
                })
                .collect(),
        };
        b.stats.mesh_decode_ms = decode_start.elapsed().as_secs_f64() * 1000.;
        b.stats.geometry_readback_bytes = size;
        b.stats.output_bytes = size;
        b.stats.validation_calls = 1;
        b.stats.materialization_calls = 1;
        if b.reuse.is_none() {
            b.stats.peak_bytes = b.stats.peak_bytes.max(
                b.stats.base_bytes
                    + b.stats.private_bytes
                    + b.stats.work_bytes
                    + 32
                    + config_size
                    + 2 * size
                    + b.stats.profiling_buffer_bytes,
            );
        }
        let validation_start = Instant::now();
        let validation = if validation_mode == ValidationMode::ChangedRegion {
            let (result, region) = b.validation.validate(&mesh);
            b.stats.validation_discovery_ms = region.scan_ms;
            b.stats.validation_local_ms = region.local_ms;
            b.stats.validation_fallback_ms = region.fallback_ms;
            b.stats.validation_changed_faces = region.changed_faces;
            b.stats.validation_affected_vertices = region.affected_vertices;
            if region.used_fallback {
                b.stats.full_validation_calls = 1;
            } else {
                b.stats.region_validation_calls = 1;
            }
            result
        } else {
            b.stats.full_validation_calls = 1;
            mesh_core::validate_mesh_with(&mesh, validation_mode)
        };
        b.stats.validation_ms = validation_start.elapsed().as_secs_f64() * 1000.;
        b.stats.materialize_ms = start.elapsed().as_secs_f64() * 1000.;
        match validation {
            Ok(_) => Ok(WinnerOutcome::Accepted {
                branch_index: index as usize,
                score,
                mesh,
                stats: b.stats,
            }),
            Err(e) => Ok(WinnerOutcome::Rejected {
                branch_index: index as usize,
                score,
                reason: e.to_string(),
                stats: b.stats,
            }),
        }
    }
}

/// Per-call options; reusable storage does not cache request or target contents.
#[derive(Clone, Copy, Debug)]
pub struct WinnerRunOptions {
    pub schedule: BranchSchedule,
    pub lookup: BranchLookup,
    pub target: [f32; 3],
    pub score_policy: ScorePolicy,
    pub timing: WinnerTiming,
    pub validation_mode: ValidationMode,
}
#[derive(Clone)]
struct ReuseDownload {
    output: wgpu::Buffer,
    selection_staging: wgpu::Buffer,
    geometry_staging: wgpu::Buffer,
    material_bind: wgpu::BindGroup,
    selected_offset: u64,
    peak_bytes: u64,
}
/// Borrowed exclusively for a synchronous run; no outstanding resident batch escapes.
pub struct WinnerWorkspace {
    poisoned: bool,
    profiler: Option<Arc<Mutex<TimestampProfiler>>>,
    validation: Arc<PreparedValidation>,
    owner: u64,
    mode: BranchMode,
    capacity: usize,
    brush: bool,
    config: wgpu::Buffer,
    private: wgpu::Buffer,
    status: wgpu::Buffer,
    scoring: wgpu::Buffer,
    selection: wgpu::Buffer,
    evaluation_bind: wgpu::BindGroup,
    download: ReuseDownload,
    setup_ms: f64,
    allocated_bytes: u64,
}
impl WinnerWorkspace {
    pub fn is_poisoned(&self) -> bool {
        self.poisoned
    }
    pub fn setup_ms(&self) -> f64 {
        self.setup_ms
    }
    /// Owned application buffers including both reusable readback staging buffers.
    /// Excludes shared engine base, driver allocations and host validation cache.
    pub fn allocated_bytes(&self) -> u64 {
        self.allocated_bytes
    }
    pub fn branch_capacity(&self) -> usize {
        self.capacity
    }
}
impl BranchEngine {
    pub fn create_winner_workspace(
        &self,
        ctx: &GpuContext,
        mode: BranchMode,
        branch_capacity: usize,
        policy: ScorePolicy,
    ) -> Result<WinnerWorkspace, GpuError> {
        let start = Instant::now();
        if self.owner != ctx.id {
            return Err(GpuError::Invalid("different GPU context".into()));
        }
        if !(1..=128).contains(&branch_capacity) || !policy.is_valid() {
            return Err(GpuError::Capacity(
                "workspace requires 1..128 branches and valid policy".into(),
            ));
        }
        let n = branch_capacity;
        let fc = self.nf + 8;
        let vc = self.nv + 4;
        if fc.max(vc).div_ceil(64) > ctx.limits().max_compute_workgroups_per_dimension as usize {
            return Err(GpuError::Capacity("branch dispatch dimension".into()));
        }
        let slots = if mode == BranchMode::DenseCopy {
            self.nf.div_ceil(self.patch_size)
        } else {
            8
        };
        let stride = slots + slots * self.patch_size * 9 + 8 * 9 + 12 + 9;
        let brush = matches!(policy, ScorePolicy::BrushField { .. });
        let config_bytes = ctx.bytes(8 + n * 13 + 5 + 1, 4)?;
        let private_bytes = ctx.bytes(n * stride, 4)?;
        let status_bytes = ctx.bytes(n * 8, 4)?;
        let scoring_bytes = ctx.bytes(
            if brush {
                self.nf + n * fc.div_ceil(64) + n
            } else {
                1
            },
            4,
        )?;
        let output_bytes = ctx.bytes(vc * 3 + fc * 9, 4)?;
        let profiling_bytes = profiling_bytes_required(ctx);
        let allocated_bytes = profiling_bytes
            + config_bytes
            + private_bytes
            + status_bytes
            + scoring_bytes
            + 32
            + 2 * output_bytes
            + 16;
        let peak_bytes = allocated_bytes + self.base.size();
        if peak_bytes > 512 * 1024 * 1024 {
            return Err(GpuError::Capacity(
                "512 MiB reusable workspace peak budget".into(),
            ));
        }
        let scopes = crate::error_scopes(&ctx.device);
        let profiler = new_profiler(ctx)?;
        let config = ctx.allocate(config_bytes, "reusable config");
        let private = ctx.allocate(private_bytes, "reusable private patches");
        let status = ctx.allocate(status_bytes, "reusable status");
        let scoring = ctx.allocate(scoring_bytes, "reusable scoring");
        let selection = ctx.allocate(32, "reusable selection");
        let output = ctx.allocate(output_bytes, "reusable winner output");
        let stage = |size, label| {
            ctx.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            })
        };
        let selection_staging = stage(16, "reusable selection readback");
        let geometry_staging = stage(output_bytes, "reusable geometry readback");
        let evaluation_bind = bind(
            ctx,
            &self.layout,
            [&self.base, &config, &private, &status, &selection, &scoring],
        );
        let material_bind = bind(
            ctx,
            &self.layout,
            [&self.base, &config, &private, &status, &output, &scoring],
        );
        ctx.queue.submit([]);
        ctx.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| GpuError::Device(e.to_string()))?;
        pollster::block_on(crate::finish_scopes(scopes))?;
        Ok(WinnerWorkspace {
            poisoned: false,
            profiler,
            validation: Arc::clone(&self.validation),
            owner: ctx.id,
            mode,
            capacity: n,
            brush,
            config,
            private,
            status,
            scoring,
            selection,
            evaluation_bind,
            download: ReuseDownload {
                output,
                selection_staging,
                geometry_staging,
                material_bind,
                selected_offset: 0,
                peak_bytes,
            },
            setup_ms: start.elapsed().as_secs_f64() * 1000.,
            allocated_bytes,
        })
    }
    pub fn evaluate_winner_reusing(
        &self,
        ctx: &GpuContext,
        workspace: &mut WinnerWorkspace,
        requests: &[Vec<SplitRequest>],
        options: WinnerRunOptions,
    ) -> Result<WinnerOutcome, GpuError> {
        if workspace.poisoned {
            return Err(GpuError::Device(
                "workspace poisoned after an operation error; recreate the workspace".into(),
            ));
        }
        if requests.is_empty() || requests.iter().any(|r| r.len() > 4) {
            return Err(GpuError::Capacity(
                "1..capacity branches and <=4 steps required".into(),
            ));
        }
        if workspace.owner != ctx.id
            || self.owner != ctx.id
            || !Arc::ptr_eq(&workspace.validation, &self.validation)
        {
            return Err(GpuError::Invalid(
                "workspace belongs to another context or engine".into(),
            ));
        }
        if requests.len() > workspace.capacity
            || workspace.brush != matches!(options.score_policy, ScorePolicy::BrushField { .. })
        {
            return Err(GpuError::Capacity(
                "workspace capacity or scoring policy variant mismatch".into(),
            ));
        }
        if !options.score_policy.is_valid() || options.target.iter().any(|x| !x.is_finite()) {
            return Err(GpuError::Invalid("invalid scoring target or policy".into()));
        }
        workspace.poisoned = true;
        let result = (|| {
            let batch = self.evaluate_internal(
                ctx,
                workspace.mode,
                options.lookup,
                requests,
                Some(options.target),
                options.score_policy,
                Some(workspace),
                options.schedule,
            )?;
            WinnerBatch {
                batch,
                pipeline: self.pipes[6].clone(),
            }
            .download_winner_with_options(ctx, options.timing, options.validation_mode)
        })();
        if result.is_ok() {
            workspace.poisoned = false;
        }
        result
    }
}
fn read_staged(
    ctx: &GpuContext,
    source: &wgpu::Buffer,
    staging: &wgpu::Buffer,
    bytes: u64,
) -> Result<Vec<u8>, GpuError> {
    let scopes = crate::error_scopes(&ctx.device);
    let mut encoder = ctx.device.create_command_encoder(&Default::default());
    encoder.copy_buffer_to_buffer(source, 0, staging, 0, bytes);
    ctx.queue.submit([encoder.finish()]);
    pollster::block_on(crate::finish_scopes(scopes))?;
    let (tx, rx) = std::sync::mpsc::channel();
    staging
        .slice(..bytes)
        .map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
    ctx.device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(|e| GpuError::Device(e.to_string()))?;
    rx.recv()
        .map_err(|e| GpuError::Device(e.to_string()))?
        .map_err(|e| GpuError::Device(e.to_string()))?;
    let result = staging
        .slice(..bytes)
        .get_mapped_range()
        .map_err(|e| GpuError::Device(e.to_string()))
        .map(|view| view.to_vec());
    staging.unmap();
    result
}

fn new_profiler(ctx: &GpuContext) -> Result<Option<Arc<Mutex<TimestampProfiler>>>, GpuError> {
    if ctx.timestamp_status() == TimestampStatus::Disabled {
        Ok(None)
    } else {
        Ok(Some(Arc::new(Mutex::new(TimestampProfiler::new(
            ctx,
            TIMESTAMP_PASS_CAPACITY,
        )?))))
    }
}
fn dispatch_profiled(
    e: &mut wgpu::CommandEncoder,
    p: &wgpu::ComputePipeline,
    b: &wgpu::BindGroup,
    x: u32,
    y: u32,
    label: &str,
    profiler: Option<&mut TimestampProfiler>,
) -> Result<(), GpuError> {
    let timestamp_writes = profiler.map(|p| p.pass(label)).transpose()?.flatten();
    let mut pass = e.begin_compute_pass(&wgpu::ComputePassDescriptor {
        label: Some(label),
        timestamp_writes,
    });
    pass.set_pipeline(p);
    pass.set_bind_group(0, b, &[]);
    pass.dispatch_workgroups(x.max(1), y, 1);
    Ok(())
}

const TIMESTAMP_PASS_CAPACITY: u32 = 32;
// Each pass reserves two 8-byte timestamp values in each of two GPU buffers.
fn profiling_bytes_required(ctx: &GpuContext) -> u64 {
    if ctx.timestamp_status() == TimestampStatus::Available {
        u64::from(TIMESTAMP_PASS_CAPACITY) * 2 * 8 * 2
    } else {
        0
    }
}
