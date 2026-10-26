//! Hybrid logical planning and real GPU polygon/position construction.
//! CPU owns selection, persistent IDs, metadata and validation/triangulation.
//! GPU evaluates position recipes and emits polygon rings/corner attributes;
//! extrusion caps and walls use compact source-face/source-edge instructions.
use crate::{GpuContext, GpuError};
use mesh_model::{CornerRecipe, FaceConstruction, OperationPlan, PolyFace, PolyMesh, VertexId};
use std::collections::{BTreeMap, BTreeSet};
#[derive(Clone, Debug, Default)]
pub struct ModelingStats {
    pub source_bytes: u64,
    pub plan_bytes: u64,
    pub output_bytes: u64,
    pub geometry_readback_bytes: u64,
    pub peak_bytes: u64,
    pub constructed_vertices: usize,
    pub constructed_faces: usize,
    pub constructed_corners: usize,
    pub compact_caps: usize,
    pub compact_sides: usize,
    pub copied_faces: usize,
    pub reused_resident_source: bool,
}
pub struct GpuModelExecutor {
    owner: u64,
    layout: wgpu::BindGroupLayout,
    pipelines: [wgpu::ComputePipeline; 2],
}
pub struct ModelCandidate {
    owner: u64,
    source: wgpu::Buffer,
    plan: wgpu::Buffer,
    output: wgpu::Buffer,
    topology: PolyMesh,
    nv: usize,
    nf: usize,
    nc: usize,
    stats: ModelingStats,
}
/// A validated publication, retaining its constructed GPU buffer for the next edit.
pub struct ModelSnapshot {
    owner: u64,
    buffer: wgpu::Buffer,
    mesh: PolyMesh,
    stats: ModelingStats,
}
impl ModelSnapshot {
    pub fn mesh(&self) -> &PolyMesh {
        &self.mesh
    }
    pub fn stats(&self) -> &ModelingStats {
        &self.stats
    }
    pub fn resident_bytes(&self) -> u64 {
        self.buffer.size()
    }
}
fn invalid(s: impl Into<String>) -> GpuError {
    GpuError::Invalid(s.into())
}
fn model_error(e: mesh_model::ModelError) -> GpuError {
    GpuError::Model(e)
}
fn id_words(id: u64) -> [u32; 2] {
    [id as u32, (id >> 32) as u32]
}
fn decode_id(w: &[u32]) -> u64 {
    u64::from(w[0]) | (u64::from(w[1]) << 32)
}
fn pack_source(mesh: &PolyMesh) -> Result<Vec<u32>, GpuError> {
    let indices: BTreeMap<_, _> = mesh
        .vertices
        .keys()
        .enumerate()
        .map(|(i, &id)| (id, i as u32))
        .collect();
    let mut words = Vec::new();
    for (id, p) in &mesh.vertices {
        words.extend(id_words(id.0));
        words.extend(p.map(f32::to_bits));
    }
    let mut corner = 0u32;
    for (id, f) in &mesh.faces {
        words.extend(id_words(id.0));
        words.extend([f.material, corner, f.vertices.len() as u32]);
        corner = corner
            .checked_add(f.vertices.len() as u32)
            .ok_or_else(|| invalid("corner count overflow"))?;
    }
    for f in mesh.faces.values() {
        for (v, uv) in f.vertices.iter().zip(&f.corner_uvs) {
            words.push(
                *indices
                    .get(v)
                    .ok_or_else(|| invalid("source references missing vertex"))?,
            );
            words.extend(uv.map(f32::to_bits));
        }
    }
    Ok(words)
}
impl GpuModelExecutor {
    pub fn new(ctx: &GpuContext) -> Result<Self, GpuError> {
        let scopes = crate::error_scopes(&ctx.device);
        let layout = ctx
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("modeling recipes"),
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
        let shader = ctx
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("GPU polygon construction"),
                source: wgpu::ShaderSource::Wgsl(include_str!("modeling.wgsl").into()),
            });
        let pipeline_layout = ctx
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            });
        let pipelines = ["construct_positions", "construct_faces"].map(|entry| {
            ctx.device
                .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                    label: Some(entry),
                    layout: Some(&pipeline_layout),
                    module: &shader,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    cache: None,
                })
        });
        pollster::block_on(crate::finish_scopes(scopes))?;
        Ok(Self {
            owner: ctx.id,
            layout,
            pipelines,
        })
    }
    pub fn backend_name(&self) -> &'static str {
        "wgpu recipe construction + CPU logical planning/validation"
    }
    /// Execute the explicit v1 anchored local recipes on the configured adapter,
    /// then decode and validate binary64 logical coordinates before publication.
    pub fn execute_precise(
        &self,
        ctx: &GpuContext,
        plan: &mesh_model::precise::PreciseOperationPlanV1,
    ) -> Result<mesh_model::precise::PreciseMeshV1, GpuError> {
        Ok(self.execute_precise_with_stats(ctx, plan)?.0)
    }
    pub fn execute_precise_with_stats(
        &self,
        ctx: &GpuContext,
        plan: &mesh_model::precise::PreciseOperationPlanV1,
    ) -> Result<(mesh_model::precise::PreciseMeshV1, ModelingStats), GpuError> {
        if self.owner != ctx.id {
            return Err(invalid("executor belongs to another GPU context"));
        }
        mesh_model::precise::validate_plan(plan).map_err(model_error)?;
        let recipes = plan
            .positions
            .iter()
            .map(|p| (p.residual, p.offset))
            .collect::<Vec<_>>();
        let (residuals, stats) = crate::precise::execute_residuals(ctx, &recipes)?;
        let mesh = mesh_model::precise::publish(plan, &residuals).map_err(model_error)?;
        Ok((mesh, stats))
    }
    pub fn execute(&self, ctx: &GpuContext, plan: &OperationPlan) -> Result<PolyMesh, GpuError> {
        Ok(self.evaluate(ctx, plan)?.finish(ctx)?.mesh)
    }
    pub fn evaluate(
        &self,
        ctx: &GpuContext,
        plan: &OperationPlan,
    ) -> Result<ModelCandidate, GpuError> {
        self.evaluate_internal(ctx, plan, None)
    }
    /// Reuses actual previously constructed source positions and corners on device.
    /// Logical source metadata must match the validated snapshot, including float bits.
    pub fn evaluate_from_snapshot(
        &self,
        ctx: &GpuContext,
        source: &ModelSnapshot,
        plan: &OperationPlan,
    ) -> Result<ModelCandidate, GpuError> {
        if source.owner != ctx.id {
            return Err(invalid("snapshot belongs to another GPU context"));
        }
        if source.mesh.game_attributes != plan.source.game_attributes
            || source.mesh.edges != plan.source.edges
            || source.mesh.faces != plan.source.faces
            || source.mesh.next_id != plan.source.next_id
            || pack_source(&source.mesh)? != pack_source(&plan.source)?
        {
            return Err(invalid("plan source differs from resident snapshot"));
        }
        self.evaluate_internal(ctx, plan, Some(&source.buffer))
    }
    fn evaluate_internal(
        &self,
        ctx: &GpuContext,
        operation: &OperationPlan,
        resident: Option<&wgpu::Buffer>,
    ) -> Result<ModelCandidate, GpuError> {
        if self.owner != ctx.id {
            return Err(invalid("executor belongs to another GPU context"));
        }
        mesh_model::validate(&operation.source).map_err(model_error)?;
        let source_words = pack_source(&operation.source)?;
        let vertices: BTreeMap<_, _> = operation
            .source
            .vertices
            .keys()
            .enumerate()
            .map(|(i, &id)| (id, i as u32))
            .collect();
        let mut source_faces = BTreeMap::new();
        let mut corner_offset = 0u32;
        for (i, (&id, f)) in operation.source.faces.iter().enumerate() {
            source_faces.insert(id, (i as u32, corner_offset, f));
            corner_offset += f.vertices.len() as u32;
        }
        let mut positions = operation.positions.iter().collect::<Vec<_>>();
        positions.sort_by_key(|r| r.vertex);
        let output_ids = positions.iter().map(|r| r.vertex).collect::<BTreeSet<_>>();
        if positions.len() != output_ids.len()
            || output_ids != operation.topology.vertices.keys().copied().collect()
        {
            return Err(invalid("position recipe IDs do not match logical output"));
        }
        let mut faces = operation.faces.iter().collect::<Vec<_>>();
        faces.sort_by_key(|r| r.face);
        if faces.len() != operation.topology.faces.len()
            || faces.iter().map(|f| f.face).collect::<BTreeSet<_>>()
                != operation.topology.faces.keys().copied().collect()
        {
            return Err(invalid("face recipe IDs do not match logical output"));
        }
        let nv = positions.len();
        let nf = faces.len();
        if nv > 100_000 || nf > 100_000 {
            return Err(GpuError::Capacity(
                "modeling supports <=100000 vertices/faces".into(),
            ));
        }
        let mut cfg = vec![0u32; 12 + nv * 16 + nf * 12];
        let face_start = 12 + nv * 16;
        let mut nc = 0usize;
        let mut caps = 0;
        let mut sides = 0;
        let mut copies = 0;
        let check_vertex = |id: VertexId| {
            if output_ids.contains(&id) {
                Ok(())
            } else {
                Err(invalid("face recipe references missing output vertex"))
            }
        };
        for (i, r) in faces.iter().enumerate() {
            let p = face_start + i * 12;
            let expected = &operation.topology.faces[&r.face];
            if !(3..=1024).contains(&expected.vertices.len())
                || expected.vertices.len() != r.corners.len()
            {
                return Err(invalid(
                    "face recipe corner count outside 3..1024 or mismatched",
                ));
            }
            cfg[p..p + 2].copy_from_slice(&id_words(r.face.0));
            cfg[p + 2] = r.material;
            cfg[p + 3] = nc as u32;
            cfg[p + 4] = expected.vertices.len() as u32;
            match &r.construction {
                FaceConstruction::SideFromEdge {
                    source_face,
                    source_corner,
                    top_a,
                    top_b,
                } => {
                    let (index, _, src) = source_faces
                        .get(source_face)
                        .ok_or_else(|| invalid("missing side source face"))?;
                    if expected.vertices.len() != 4 || *source_corner as usize >= src.vertices.len()
                    {
                        return Err(invalid("invalid side source edge"));
                    }
                    check_vertex(*top_a)?;
                    check_vertex(*top_b)?;
                    for id in [
                        src.vertices[*source_corner as usize],
                        src.vertices[(*source_corner as usize + 1) % src.vertices.len()],
                    ] {
                        check_vertex(id)?;
                    }
                    cfg[p + 5] = 2;
                    cfg[p + 6] = *index;
                    cfg[p + 7] = *source_corner;
                    cfg[p + 8..p + 10].copy_from_slice(&id_words(top_a.0));
                    cfg[p + 10..p + 12].copy_from_slice(&id_words(top_b.0));
                    sides += 1;
                }
                FaceConstruction::CapFromFace {
                    source_face,
                    vertices: mapped,
                } => {
                    let (index, offset, src) = source_faces
                        .get(source_face)
                        .ok_or_else(|| invalid("missing cap source face"))?;
                    if mapped.len() != src.vertices.len() || mapped.len() != expected.vertices.len()
                    {
                        return Err(invalid("cap remap size mismatch"));
                    }
                    cfg[p + 5] = 1;
                    cfg[p + 6] = *index;
                    cfg[p + 7] = cfg.len() as u32;
                    for (k, id) in mapped.iter().enumerate() {
                        check_vertex(*id)?;
                        cfg.extend([
                            0,
                            id.0 as u32,
                            (id.0 >> 32) as u32,
                            *offset + k as u32,
                            0,
                            0,
                        ]);
                    }
                    caps += 1;
                }
                FaceConstruction::Corners => {
                    let copy_source = r.corners.first().and_then(|corner| {
                        if let CornerRecipe::Source { face, .. } = corner {
                            Some(*face)
                        } else {
                            None
                        }
                    });
                    let copied=copy_source.and_then(|id|source_faces.get(&id)).filter(|(_,_,src)|src.vertices.len()==r.corners.len()).filter(|(_,_,src)|r.corners.iter().enumerate().all(|(k,c)|matches!(c,CornerRecipe::Source{face,corner,vertex} if Some(*face)==copy_source&&*corner as usize==k&&*vertex==src.vertices[k])));
                    if let Some((index, _, src)) = copied {
                        for &id in &src.vertices {
                            check_vertex(id)?;
                        }
                        cfg[p + 5] = 0;
                        cfg[p + 6] = *index;
                        copies += 1;
                    } else {
                        cfg[p + 5] = 3;
                        cfg[p + 7] = cfg.len() as u32;
                        for c in &r.corners {
                            match c {
                                CornerRecipe::Source {
                                    face,
                                    corner,
                                    vertex,
                                } => {
                                    check_vertex(*vertex)?;
                                    let (_, offset, src) = source_faces
                                        .get(face)
                                        .ok_or_else(|| invalid("missing corner source face"))?;
                                    if *corner as usize >= src.vertices.len() {
                                        return Err(invalid("corner source index out of bounds"));
                                    }
                                    cfg.extend([
                                        0,
                                        vertex.0 as u32,
                                        (vertex.0 >> 32) as u32,
                                        *offset + *corner,
                                        0,
                                        0,
                                    ]);
                                }
                                CornerRecipe::Explicit { vertex, uv } => {
                                    check_vertex(*vertex)?;
                                    if uv.iter().any(|x| !x.is_finite()) {
                                        return Err(invalid("nonfinite corner recipe"));
                                    }
                                    cfg.extend([
                                        1,
                                        vertex.0 as u32,
                                        (vertex.0 >> 32) as u32,
                                        0,
                                        uv[0].to_bits(),
                                        uv[1].to_bits(),
                                    ]);
                                }
                            }
                        }
                    }
                }
            }
            nc = nc
                .checked_add(expected.vertices.len())
                .ok_or_else(|| invalid("corner count overflow"))?;
        }
        for (i, r) in positions.iter().enumerate() {
            let p = 12 + i * 16;
            if r.terms.len() > 64
                || r.matrix
                    .iter()
                    .flatten()
                    .chain(&r.offset)
                    .any(|x| !x.is_finite())
            {
                return Err(invalid("invalid position recipe"));
            }
            cfg[p..p + 2].copy_from_slice(&id_words(r.vertex.0));
            cfg[p + 2] = cfg.len() as u32;
            cfg[p + 3] = r.terms.len() as u32;
            for k in 0..9 {
                cfg[p + 4 + k] = r.matrix[k / 3][k % 3].to_bits();
            }
            for k in 0..3 {
                cfg[p + 13 + k] = r.offset[k].to_bits();
            }
            for t in &r.terms {
                if !t.weight.is_finite() {
                    return Err(invalid("nonfinite recipe weight"));
                }
                cfg.extend([
                    *vertices
                        .get(&t.source)
                        .ok_or_else(|| invalid("missing position source vertex"))?,
                    t.weight.to_bits(),
                ]);
            }
        }
        let source_face_offset = operation.source.vertices.len() * 5;
        let source_corner_offset = source_face_offset + operation.source.faces.len() * 5;
        let out_face = nv * 5;
        let out_corner = out_face + nf * 5;
        let output_words = out_corner + nc * 3;
        cfg[..12].copy_from_slice(&[
            nv as u32,
            nf as u32,
            nc as u32,
            12,
            face_start as u32,
            // Runtime bit mask for shader f32 materialization. Must remain zero:
            // it preserves every value bit while forbidding multiply/add contraction.
            0,
            0,
            source_face_offset as u32,
            out_face as u32,
            out_corner as u32,
            output_words as u32,
            source_corner_offset as u32,
        ]);
        let sizes = [
            ctx.bytes(source_words.len(), 4)?,
            ctx.bytes(cfg.len(), 4)?,
            ctx.bytes(output_words, 4)?,
        ];
        if sizes[0] + sizes[1] + 2 * sizes[2] > 512 * 1024 * 1024 {
            return Err(GpuError::Capacity("512 MiB modeling buffer budget".into()));
        }
        for count in [nv, nf] {
            if count.div_ceil(64) > ctx.limits().max_compute_workgroups_per_dimension as usize {
                return Err(GpuError::Capacity("modeling dispatch dimension".into()));
            }
        }
        let scopes = crate::error_scopes(&ctx.device);
        let source = resident
            .cloned()
            .unwrap_or_else(|| ctx.init(bytemuck::cast_slice(&source_words), "model source"));
        let packed = ctx.init(bytemuck::cast_slice(&cfg), "model instructions");
        let output = ctx.allocate(sizes[2], "GPU constructed polygons");
        let bind = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.layout,
            entries: &[&source, &packed, &output]
                .iter()
                .enumerate()
                .map(|(i, b)| wgpu::BindGroupEntry {
                    binding: i as u32,
                    resource: b.as_entire_binding(),
                })
                .collect::<Vec<_>>(),
        });
        let mut encoder = ctx.device.create_command_encoder(&Default::default());
        for (pipeline, count) in self.pipelines.iter().zip([nv, nf]) {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.dispatch_workgroups(count.div_ceil(64).max(1) as u32, 1, 1);
        }
        ctx.queue.submit([encoder.finish()]);
        pollster::block_on(crate::finish_scopes(scopes))?;
        let stats = ModelingStats {
            source_bytes: sizes[0],
            plan_bytes: sizes[1],
            output_bytes: sizes[2],
            peak_bytes: sizes[0] + sizes[1] + 2 * sizes[2],
            constructed_vertices: nv,
            constructed_faces: nf,
            constructed_corners: nc,
            compact_caps: caps,
            compact_sides: sides,
            copied_faces: copies,
            reused_resident_source: resident.is_some(),
            ..Default::default()
        };
        Ok(ModelCandidate {
            owner: ctx.id,
            source,
            plan: packed,
            output,
            topology: operation.topology.clone(),
            nv,
            nf,
            nc,
            stats,
        })
    }
}
impl ModelCandidate {
    pub fn stats(&self) -> &ModelingStats {
        &self.stats
    }
    /// Reads the actual GPU output and validates before publishing any snapshot.
    pub fn finish(mut self, ctx: &GpuContext) -> Result<ModelSnapshot, GpuError> {
        if self.owner != ctx.id {
            return Err(invalid("candidate belongs to another GPU context"));
        }
        let bytes = ctx.read(&self.output, self.output.size())?;
        self.stats.geometry_readback_bytes = bytes.len() as u64;
        let w: Vec<u32> = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|x| u32::from_le_bytes(*x))
            .collect();
        let mut mesh = self.topology.clone();
        mesh.vertices.clear();
        mesh.faces.clear();
        let mut ids = Vec::with_capacity(self.nv);
        for i in 0..self.nv {
            let v = &w[i * 5..];
            let id = VertexId(decode_id(v));
            if mesh
                .vertices
                .insert(id, std::array::from_fn(|k| f32::from_bits(v[2 + k])))
                .is_some()
            {
                return Err(invalid("GPU emitted duplicate vertex ID"));
            }
            ids.push(id);
        }
        let face_start = self.nv * 5;
        let corner_start = face_start + self.nf * 5;
        for i in 0..self.nf {
            let f = &w[face_start + i * 5..];
            let id = mesh_model::FaceId(decode_id(f));
            let start = f[3] as usize;
            let count = f[4] as usize;
            if !(3..=1024).contains(&count)
                || start.checked_add(count).is_none_or(|end| end > self.nc)
            {
                return Err(invalid("GPU emitted invalid face range"));
            }
            let mut vertices = Vec::new();
            let mut corner_uvs = Vec::new();
            for k in start..start + count {
                let c = &w[corner_start + k * 3..];
                vertices.push(
                    *ids.get(c[0] as usize)
                        .ok_or_else(|| invalid("GPU emitted invalid vertex reference"))?,
                );
                corner_uvs.push([f32::from_bits(c[1]), f32::from_bits(c[2])]);
            }
            if mesh
                .faces
                .insert(
                    id,
                    PolyFace {
                        quad_diagonal: self.topology.faces[&id].quad_diagonal,
                        shading: self.topology.faces[&id].shading,
                        vertices,
                        corner_uvs,
                        material: f[2],
                        // Loop boundaries are checked CPU logical-plan metadata;
                        // all flattened indices and UVs above are GPU output.
                        hole_starts: self
                            .topology
                            .faces
                            .get(&id)
                            .ok_or_else(|| invalid("GPU emitted unknown face ID"))?
                            .hole_starts
                            .clone(),
                        hole_names: self.topology.faces[&id].hole_names.clone(),
                    },
                )
                .is_some()
            {
                return Err(invalid("GPU emitted duplicate face ID"));
            }
        }
        if mesh.faces != self.topology.faces
            || mesh.vertices.keys().ne(self.topology.vertices.keys())
        {
            return Err(invalid(
                "GPU construction differs from planned logical IDs/corners",
            ));
        }
        mesh_model::validate(&mesh).map_err(model_error)?;
        // Source and plan stay alive until readback + validation completes.
        drop((self.source, self.plan));
        Ok(ModelSnapshot {
            owner: ctx.id,
            buffer: self.output,
            mesh,
            stats: self.stats,
        })
    }
}
