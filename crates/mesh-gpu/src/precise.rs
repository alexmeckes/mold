//! Explicit anchored-residual recipe execution. This path never constructs a
//! world-f32 shadow mesh and never falls back to CPU recipe evaluation.
use crate::{GpuContext, GpuError, modeling::ModelingStats};
use mesh_model::precise::PreciseResidualPairV1;

/// Device-local immutable state shared across precise edits. The lock only
/// covers first construction and handle cloning, never dispatch or readback.
#[derive(Clone)]
pub(super) struct ResidualPipeline {
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::ComputePipeline,
}

impl ResidualPipeline {
    fn for_context(ctx: &GpuContext) -> Result<Self, GpuError> {
        let mut slot = ctx
            .residual_pipeline
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if let Some(ready) = slot.as_ref() {
            return Ok(ready.clone());
        }
        let ready = Self::new(ctx)?;
        *slot = Some(ready.clone());
        Ok(ready)
    }

    fn new(ctx: &GpuContext) -> Result<Self, GpuError> {
        let scopes = crate::error_scopes(&ctx.device);
        let layout = ctx
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("precise local recipes v1"),
                entries: &(0..2)
                    .map(|binding| wgpu::BindGroupLayoutEntry {
                        binding,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage {
                                read_only: binding == 0,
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
                label: Some("anchored residual construction v1"),
                source: wgpu::ShaderSource::Wgsl(include_str!("precise.wgsl").into()),
            });
        let pipeline_layout = ctx
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            });
        let pipeline = ctx
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("construct_precise_residuals"),
                layout: Some(&pipeline_layout),
                module: &shader,
                entry_point: Some("construct_precise_residuals"),
                compilation_options: Default::default(),
                cache: None,
            });
        pollster::block_on(crate::finish_scopes(scopes))?;
        Ok(Self { layout, pipeline })
    }
}

/// Evaluate the v1 local additions on the configured device. Anchors are not
/// uploaded: they remain immutable binary64 logical metadata during execution.
pub(crate) fn execute_residuals(
    ctx: &GpuContext,
    recipes: &[([f32; 3], [f32; 3])],
) -> Result<(Vec<PreciseResidualPairV1>, ModelingStats), GpuError> {
    if recipes.len() > 100_000 {
        return Err(GpuError::Capacity(
            "precise recipes require at most 100000 vertices".into(),
        ));
    }
    // A topology-only edit or validated no-op has no residual arithmetic to run.
    // Publication still validates all geometry checks; no CPU recipe fallback occurs.
    if recipes.is_empty() {
        return Ok((Vec::new(), ModelingStats::default()));
    }
    if recipes
        .iter()
        .any(|(source, offset)| source.iter().chain(offset).any(|value| !value.is_finite()))
    {
        return Err(GpuError::Invalid("nonfinite precise recipe".into()));
    }
    let groups = recipes.len().div_ceil(64);
    if groups > ctx.limits().max_compute_workgroups_per_dimension as usize {
        return Err(GpuError::Capacity("precise dispatch dimension".into()));
    }
    let mut words = Vec::with_capacity(2 + recipes.len() * 6);
    words.push(recipes.len() as u32);
    // Runtime zero is an integer bit-materialization barrier in the shader;
    // unlike a shader literal, Metal cannot reassociate through its unknown bits.
    words.push(0);
    for (source, offset) in recipes {
        words.extend(source.map(f32::to_bits));
        words.extend(offset.map(f32::to_bits));
    }
    let input_bytes = ctx.bytes(words.len(), 4)?;
    let output_bytes = ctx.bytes(recipes.len(), 24)?;
    let peak_bytes = input_bytes + 2 * output_bytes;
    if peak_bytes > 512 * 1024 * 1024 {
        return Err(GpuError::Capacity("512 MiB precise buffer budget".into()));
    }
    let ResidualPipeline { layout, pipeline } = ResidualPipeline::for_context(ctx)?;
    let scopes = crate::error_scopes(&ctx.device);
    let packed = ctx.init(bytemuck::cast_slice(&words), "precise residual recipes");
    let output = ctx.allocate(output_bytes, "precise GPU residuals");
    let bind = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &layout,
        entries: &[&packed, &output]
            .iter()
            .enumerate()
            .map(|(i, buffer)| wgpu::BindGroupEntry {
                binding: i as u32,
                resource: buffer.as_entire_binding(),
            })
            .collect::<Vec<_>>(),
    });
    let mut encoder = ctx.device.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind, &[]);
        pass.dispatch_workgroups(groups as u32, 1, 1);
    }
    ctx.queue.submit([encoder.finish()]);
    pollster::block_on(crate::finish_scopes(scopes))?;
    let bytes = ctx.read(&output, output_bytes)?;
    let residuals = bytes
        .as_chunks::<24>()
        .0
        .iter()
        .map(|chunk| {
            std::array::from_fn(|part| {
                std::array::from_fn(|axis| {
                    let start = (part * 3 + axis) * 4;
                    f32::from_le_bytes(chunk[start..start + 4].try_into().unwrap())
                })
            })
        })
        .collect();
    Ok((
        residuals,
        ModelingStats {
            plan_bytes: input_bytes,
            output_bytes,
            geometry_readback_bytes: bytes.len() as u64,
            peak_bytes,
            constructed_vertices: recipes.len(),
            ..Default::default()
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actual_gpu_compensation_matches_staged_f32_arithmetic() {
        let ctx = GpuContext::new().unwrap();
        eprintln!("compensated residual adapter: {:?}", ctx.adapter_info());
        let tiny = f32::from_bits(0x3300_0000); // 2^-25, normal f32.
        let recipes = [
            ([1., -1., 0.5], [tiny, -tiny, tiny * 0.25]),
            ([1.000_000_1, -1.000_000_1, 16_777_216.], [-1., 1., 1.]),
            ([1., -1., 0.125], [-tiny, tiny, -tiny * 0.125]),
        ];
        assert!(ctx.residual_pipeline.lock().unwrap().is_none());
        assert!(execute_residuals(&ctx, &[]).unwrap().0.is_empty());
        assert!(execute_residuals(&ctx, &[([f32::NAN; 3], [0.; 3])]).is_err());
        assert!(ctx.residual_pipeline.lock().unwrap().is_none());
        let (actual, stats) = execute_residuals(&ctx, &recipes).unwrap();
        let ready = ctx
            .residual_pipeline
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .pipeline
            .clone();
        let (repeated, second_stats) = execute_residuals(&ctx, &recipes).unwrap();
        assert_eq!(
            ready,
            ctx.residual_pipeline
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .pipeline
        );
        assert_eq!(actual, repeated);
        assert_eq!(
            second_stats.geometry_readback_bytes,
            stats.geometry_readback_bytes
        );
        assert_eq!(stats.geometry_readback_bytes, (recipes.len() * 24) as u64);
        let mut nonzero_errors = 0;
        for (pair, (a, b)) in actual.iter().zip(recipes) {
            for axis in 0..3 {
                let sum = a[axis] + b[axis];
                let recovered_b = sum - a[axis];
                let recovered_a = sum - recovered_b;
                let error_a = a[axis] - recovered_a;
                let error_b = b[axis] - recovered_b;
                let error = error_a + error_b;
                assert_eq!(pair[0][axis].to_bits(), sum.to_bits());
                assert_eq!(pair[1][axis].to_bits(), error.to_bits());
                assert_eq!(
                    f64::from(pair[0][axis]) + f64::from(pair[1][axis]),
                    f64::from(a[axis]) + f64::from(b[axis])
                );
                nonzero_errors += usize::from(error != 0.);
            }
        }
        assert!(
            nonzero_errors >= 5,
            "positive, negative and small tails must be retained"
        );
    }
}
