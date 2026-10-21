//! Static connectivity comparison. CPU construction and query-key resolution are explicit setup.
use crate::{GpuContext, GpuError};
use mesh_core::Mesh;
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Instant,
};
const NONE: u32 = u32::MAX;
#[derive(Debug, Clone)]
pub struct LayoutStorageReport {
    pub setup_ms: f64,
    pub resident_bytes: u64,
    pub upload_bytes: u64,
    pub patch_count: usize,
    pub crossing_edges: usize,
    pub duplicate_edge_records: usize,
    pub halo_faces: usize,
}
#[derive(Debug)]
pub struct LayoutRun {
    pub faces: Vec<[u32; 2]>,
    pub host_wall_ms: f64,
    pub upload_bytes: u64,
    pub readback_bytes: u64,
}
#[derive(Debug)]
pub struct LayoutQueryReport {
    pub indexed: LayoutRun,
    pub patched: LayoutRun,
    pub key_resolution_ms: f64,
}
pub struct LayoutComparison {
    pub common_setup_ms: f64,
    order: std::sync::atomic::AtomicUsize,
    indexed: wgpu::Buffer,
    patched: wgpu::Buffer,
    owner: u64,
    edge_keys: Vec<[u32; 2]>,
    lookup: BTreeMap<[u32; 2], u32>,
    patch_query: Vec<u32>,
    pub indexed_storage: LayoutStorageReport,
    pub patched_storage: LayoutStorageReport,
    layout: wgpu::BindGroupLayout,
    pipelines: [wgpu::ComputePipeline; 2],
}
fn key(a: u32, b: u32) -> [u32; 2] {
    [a.min(b), a.max(b)]
}
impl LayoutComparison {
    pub fn new(ctx: &GpuContext, mesh: &Mesh, patch_size: usize) -> Result<Self, GpuError> {
        if patch_size == 0 {
            return Err(GpuError::Invalid("patch size must be positive".into()));
        }
        let start = Instant::now();
        mesh_core::validate_mesh(mesh).map_err(|e| GpuError::Invalid(e.to_string()))?;
        if mesh.triangles.len() > u32::MAX as usize / 3 {
            return Err(GpuError::Capacity("halfedge IDs".into()));
        }
        let mut incidence: BTreeMap<[u32; 2], Vec<u32>> = BTreeMap::new();
        for (f, t) in mesh.triangles.iter().enumerate() {
            for c in 0..3 {
                incidence
                    .entry(key(t[c], t[(c + 1) % 3]))
                    .or_default()
                    .push((f * 3 + c) as u32);
            }
        }
        let edge_keys: Vec<_> = incidence.keys().copied().collect();
        let lookup = edge_keys
            .iter()
            .enumerate()
            .map(|(i, k)| (*k, i as u32))
            .collect();
        let common_setup_ms = start.elapsed().as_secs_f64() * 1000.;
        // Packed SoA: edge representative; halfedge face, twin, origin, next; vertex representative.
        let nh = mesh.triangles.len() * 3;
        let mut indexed = vec![0u32; 3];
        indexed[0] = 3;
        indexed.extend(incidence.values().map(|h| h[0]));
        indexed[1] = indexed.len() as u32;
        indexed.extend((0..nh).map(|h| (h / 3) as u32));
        indexed[2] = indexed.len() as u32;
        let mut twins = vec![NONE; nh];
        for hs in incidence.values() {
            if hs.len() == 2 {
                twins[hs[0] as usize] = hs[1];
                twins[hs[1] as usize] = hs[0];
            }
        }
        indexed.extend(twins);
        indexed.extend(mesh.triangles.iter().flatten().copied());
        indexed.extend((0..nh).map(|h| ((h / 3) * 3 + (h + 1) % 3) as u32));
        let mut vr = vec![NONE; mesh.positions.len()];
        for (h, &v) in mesh.triangles.iter().flatten().enumerate() {
            vr[v as usize] = h as u32;
        }
        indexed.extend(vr);
        ctx.bytes(indexed.len(), 4)?;
        let scopes = crate::error_scopes(&ctx.device);
        let ib = ctx.init(bytemuck::cast_slice(&indexed), "indexed halfedge SoA");
        ctx.queue.submit([]);
        ctx.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| GpuError::Device(e.to_string()))?;
        pollster::block_on(crate::finish_scopes(scopes))?;
        let indexed_storage = LayoutStorageReport {
            setup_ms: start.elapsed().as_secs_f64() * 1000.,
            resident_bytes: ib.size(),
            upload_bytes: (indexed.len() * 4) as u64,
            patch_count: 0,
            crossing_edges: 0,
            duplicate_edge_records: 0,
            halo_faces: 0,
        };
        let start = Instant::now();
        let patches = mesh.triangles.len().div_ceil(patch_size);
        let mut packed = vec![1u32];
        let mut patch_query = vec![0; edge_keys.len()];
        let mut records = Vec::new();
        let mut crossing = 0;
        let mut halos = 0;
        let mut buckets = vec![Vec::new(); patches];
        for (edge, (endpoints, hs)) in incidence.iter().enumerate() {
            let owner = hs[0] as usize / 3 / patch_size;
            buckets[owner].push((edge, (endpoints, hs)));
            if let Some(&other) = hs.get(1) {
                let neighbor = other as usize / 3 / patch_size;
                if neighbor != owner {
                    crossing += 1;
                    buckets[neighbor].push((edge, (endpoints, hs)));
                }
            }
        }
        // Each edge is visited at most twice across these precomputed buckets.
        for (p, selected) in buckets.into_iter().enumerate() {
            let lo = p * patch_size;
            let hi = ((p + 1) * patch_size).min(mesh.triangles.len());
            let mut faces: BTreeSet<u32> = (lo as u32..hi as u32).collect();
            for (_, (_, hs)) in &selected {
                for h in *hs {
                    faces.insert(*h / 3);
                }
            }
            halos += faces.len() - (hi - lo);
            let faces: Vec<_> = faces.into_iter().collect();
            let base = packed.len() as u32;
            packed.extend(&faces);
            let local: BTreeMap<_, _> = faces
                .iter()
                .enumerate()
                .map(|(i, f)| (*f, i as u32))
                .collect();
            let verts: BTreeSet<_> = faces
                .iter()
                .flat_map(|f| mesh.triangles[*f as usize])
                .collect();
            let verts: Vec<_> = verts.into_iter().collect();
            let vm: BTreeMap<_, _> = verts
                .iter()
                .enumerate()
                .map(|(i, v)| (*v, i as u32))
                .collect();
            packed.push(verts.len() as u32);
            packed.extend(&verts);
            for f in &faces {
                packed.extend(mesh.triangles[*f as usize].map(|v| vm[&v]));
            }
            for (edge, (endpoints, hs)) in selected {
                if hs[0] as usize / 3 / patch_size == p {
                    patch_query[edge] = (records.len() / 5) as u32;
                }
                records.extend([
                    base,
                    local[&(hs[0] / 3)],
                    hs.get(1).map_or(NONE, |h| local[&(h / 3)]),
                    vm[&endpoints[0]],
                    vm[&endpoints[1]],
                ]);
            }
        }
        let record_count = records.len() / 5;
        packed[0] = packed.len() as u32;
        packed.extend(records);
        ctx.bytes(packed.len(), 4)?;
        let scopes = crate::error_scopes(&ctx.device);
        let pb = ctx.init(bytemuck::cast_slice(&packed), "patch local connectivity");
        ctx.queue.submit([]);
        ctx.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| GpuError::Device(e.to_string()))?;
        pollster::block_on(crate::finish_scopes(scopes))?;
        let patched_storage = LayoutStorageReport {
            setup_ms: common_setup_ms + start.elapsed().as_secs_f64() * 1000.,
            resident_bytes: pb.size(),
            upload_bytes: (packed.len() * 4) as u64,
            patch_count: patches,
            crossing_edges: crossing,
            duplicate_edge_records: record_count - edge_keys.len(),
            halo_faces: halos,
        };
        let scopes = crate::error_scopes(&ctx.device);
        let layout = ctx
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: None,
                entries: &(0..3)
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
                    .collect::<Vec<_>>(),
            });
        let pl = ctx
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            });
        let module = ctx
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: None,
                source: wgpu::ShaderSource::Wgsl(include_str!("layout_queries.wgsl").into()),
            });
        let pipelines = ["indexed", "patched"].map(|entry| {
            ctx.device
                .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                    label: Some(entry),
                    layout: Some(&pl),
                    module: &module,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    cache: None,
                })
        });
        pollster::block_on(crate::finish_scopes(scopes))?;
        Ok(Self {
            order: std::sync::atomic::AtomicUsize::new(0),
            common_setup_ms,
            indexed: ib,
            patched: pb,
            owner: ctx.id,
            edge_keys,
            lookup,
            patch_query,
            indexed_storage,
            patched_storage,
            layout,
            pipelines,
        })
    }
    pub fn edges(&self) -> &[[u32; 2]] {
        &self.edge_keys
    }
    pub fn query(
        &self,
        ctx: &GpuContext,
        edges: &[[u32; 2]],
    ) -> Result<LayoutQueryReport, GpuError> {
        if ctx.id != self.owner {
            return Err(GpuError::Invalid(
                "layout belongs to another GPU context".into(),
            ));
        }
        let start = Instant::now();
        let ids: Vec<u32> = edges
            .iter()
            .map(|e| {
                self.lookup
                    .get(&key(e[0], e[1]))
                    .copied()
                    .ok_or_else(|| GpuError::Invalid("query edge absent".into()))
            })
            .collect::<Result<_, _>>()?;
        let patch_ids: Vec<_> = ids.iter().map(|i| self.patch_query[*i as usize]).collect();
        let key_resolution_ms = start.elapsed().as_secs_f64() * 1000.;
        let (indexed, patched) = if self
            .order
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            .is_multiple_of(2)
        {
            (self.run(ctx, 0, &ids)?, self.run(ctx, 1, &patch_ids)?)
        } else {
            let p = self.run(ctx, 1, &patch_ids)?;
            (self.run(ctx, 0, &ids)?, p)
        };
        Ok(LayoutQueryReport {
            indexed,
            patched,
            key_resolution_ms,
        })
    }
    fn run(&self, ctx: &GpuContext, which: usize, ids: &[u32]) -> Result<LayoutRun, GpuError> {
        if ids.is_empty() {
            return Ok(LayoutRun {
                faces: vec![],
                host_wall_ms: 0.,
                upload_bytes: 0,
                readback_bytes: 0,
            });
        }
        let groups = ids.len().div_ceil(64);
        if groups > ctx.limits().max_compute_workgroups_per_dimension as usize {
            return Err(GpuError::Capacity("query dispatch".into()));
        }
        ctx.bytes(ids.len(), 4)?;
        let size = ctx.bytes(ids.len(), 8)?;
        let start = Instant::now();
        let scopes = crate::error_scopes(&ctx.device);
        let q = ctx.init(bytemuck::cast_slice(ids), "query edge IDs");
        let out = ctx.allocate(size, "incident faces");
        let source = if which == 0 {
            &self.indexed
        } else {
            &self.patched
        };
        let buffers = [source, &q, &out];
        let entries: Vec<_> = buffers
            .iter()
            .enumerate()
            .map(|(i, b)| wgpu::BindGroupEntry {
                binding: i as u32,
                resource: b.as_entire_binding(),
            })
            .collect();
        let bind = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.layout,
            entries: &entries,
        });
        let mut encoder = ctx.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&self.pipelines[which]);
            pass.set_bind_group(0, &bind, &[]);
            pass.dispatch_workgroups(groups as u32, 1, 1);
        }
        ctx.queue.submit([encoder.finish()]);
        pollster::block_on(crate::finish_scopes(scopes))?;
        let bytes = ctx.read(&out, size)?;
        let faces = bytes
            .as_chunks::<8>()
            .0
            .iter()
            .map(|b| {
                [
                    u32::from_le_bytes(b[..4].try_into().unwrap()),
                    u32::from_le_bytes(b[4..].try_into().unwrap()),
                ]
            })
            .collect();
        Ok(LayoutRun {
            faces,
            host_wall_ms: start.elapsed().as_secs_f64() * 1000.,
            upload_bytes: (ids.len() * 4) as u64,
            readback_bytes: size,
        })
    }
}
