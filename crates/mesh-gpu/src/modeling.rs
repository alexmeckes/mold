//! Hybrid logical planning and real GPU polygon/position construction.
//! CPU owns selection, persistent IDs, metadata and validation/triangulation.
//! GPU evaluates position recipes and emits polygon rings/corner attributes;
//! extrusion caps and walls use compact source-face/source-edge instructions.
use crate::{GpuContext, GpuError};
use mesh_model::{CornerRecipe, FaceConstruction, OperationPlan, PolyMesh, VertexId};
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
    allow_self_intersections: bool,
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
        if operation.allow_self_intersections {
            mesh_model::validate_topology(&operation.source).map_err(model_error)?;
        } else {
            mesh_model::validate(&operation.source).map_err(model_error)?;
        }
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
            if operation.literal_positions && !r.is_literal() {
                return Err(invalid(
                    "literal positions require finite offsets and unmodified constant recipes",
                ));
            }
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
            u32::from(operation.literal_positions),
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
            allow_self_intersections: operation.allow_self_intersections,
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
        let mut mesh = self.topology;
        decode_model_output(&mut mesh, &bytes, self.nc)?;
        if self.allow_self_intersections {
            mesh_model::validate_topology(&mesh).map_err(model_error)?;
        } else {
            mesh_model::validate(&mesh).map_err(model_error)?;
        }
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

/// The shader emits one record per submitted row in persistent-ID order. Validate
/// each GPU row against its corresponding logical row before publishing the mesh.
fn decode_model_output(
    mesh: &mut PolyMesh,
    bytes: &[u8],
    corner_count: usize,
) -> Result<(), GpuError> {
    let vertex_count = mesh.vertices.len();
    let face_count = mesh.faces.len();
    let face_start = vertex_count * 5;
    let corner_start = face_start + face_count * 5;
    let (words, trailing) = bytes.as_chunks::<4>();
    if !trailing.is_empty() || words.len() < corner_start + corner_count * 3 {
        return Err(invalid("GPU emitted an incomplete polygon buffer"));
    }
    let word = |i: usize| u32::from_le_bytes(words[i]);
    let id = |i| u64::from(word(i)) | (u64::from(word(i + 1)) << 32);
    let mut ids = Vec::with_capacity(vertex_count);
    for (i, (&vertex, position)) in mesh.vertices.iter_mut().enumerate() {
        let row = i * 5;
        if id(row) != vertex.0 {
            return Err(invalid("GPU vertex ID differs from planned output"));
        }
        *position = std::array::from_fn(|k| f32::from_bits(word(row + 2 + k)));
        ids.push(vertex);
    }
    for (i, (&face, logical)) in mesh.faces.iter_mut().enumerate() {
        let row = face_start + i * 5;
        let start = word(row + 3) as usize;
        let count = word(row + 4) as usize;
        if id(row) != face.0 || word(row + 2) != logical.material {
            return Err(invalid(
                "GPU face ID or material differs from planned output",
            ));
        }
        if !(3..=1024).contains(&count)
            || count != logical.vertices.len()
            || count != logical.corner_uvs.len()
            || start
                .checked_add(count)
                .is_none_or(|end| end > corner_count)
        {
            return Err(invalid("GPU emitted invalid face range"));
        }
        for k in 0..count {
            let offset = corner_start + (start + k) * 3;
            let vertex = ids
                .get(word(offset) as usize)
                .ok_or_else(|| invalid("GPU emitted invalid vertex reference"))?;
            let uv = [
                f32::from_bits(word(offset + 1)),
                f32::from_bits(word(offset + 2)),
            ];
            if *vertex != logical.vertices[k] || uv != logical.corner_uvs[k] {
                return Err(invalid(
                    "GPU construction differs from planned logical IDs/corners",
                ));
            }
            // Numeric equality permits opposite signs on zero. Publish actual
            // device bits just as decoding into a new corner vector would.
            logical.corner_uvs[k] = uv;
        }
    }
    Ok(())
}

#[cfg(test)]
mod decode_tests {
    use super::*;

    #[test]
    fn decoded_geometry_uses_device_bits_and_checks_every_logical_record() {
        let mesh = mesh_model::obj::import_obj(
            "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n",
            &mesh_model::obj::ImportOptions::default(),
            1,
        )
        .unwrap()
        .mesh;
        let mut words = pack_source(&mesh).unwrap();
        // pack_source uses exactly the same layout as a materialized buffer.
        let signed_zero = (-0_f32).to_bits();
        words[2] = signed_zero;
        words[21] = signed_zero;
        let decode = |words: &[u32]| {
            let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
            let mut output = mesh.clone();
            decode_model_output(&mut output, &bytes, 3)?;
            Ok::<_, GpuError>(output)
        };
        let actual = decode(&words).unwrap();
        assert_eq!(
            actual.vertices.first_key_value().unwrap().1[0].to_bits(),
            signed_zero
        );
        assert_eq!(
            actual.faces.first_key_value().unwrap().1.corner_uvs[0][0].to_bits(),
            signed_zero
        );
        for (i, value) in [
            (0, u32::MAX),
            (15, u32::MAX),
            (17, 9),
            (18, u32::MAX),
            (19, 2),
            (20, u32::MAX),
            (20, 1),
            (21, 1f32.to_bits()),
        ] {
            let mut wrong = words.clone();
            wrong[i] = value;
            assert!(decode(&wrong).is_err(), "field {i}");
        }
        assert!(decode(&words[..words.len() - 1]).is_err());
    }
}
