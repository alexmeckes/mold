//! Opt-in device timestamps. Host instrumentation time is reported separately.
//! Resources are reused after collection has waited, decoded and unmapped staging.
use crate::{GpuContext, GpuError};
use std::{sync::mpsc, time::Instant};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimestampStatus {
    Disabled,
    Unsupported,
    Available,
}
#[derive(Clone, Debug)]
pub struct DevicePhase {
    pub name: String,
    pub milliseconds: Option<f64>,
    pub valid: bool,
    pub invalid_reason: Option<String>,
    pub start_ticks: u64,
    pub end_ticks: u64,
}
#[derive(Clone, Debug)]
pub struct DeviceProfile {
    pub status: TimestampStatus,
    pub phases: Vec<DevicePhase>,
    pub timestamp_period_ns: Option<f32>,
    /// Exact capacity of the reusable resolve and staging buffers. Query-set
    /// internal allocation size is backend-dependent and is not included.
    pub buffer_bytes: u64,
    pub query_capacity: u32,
    pub query_count: u32,
    pub host_collect_ms: f64,
    /// Host label reservation and query resolve/copy encoding calls only.
    /// Excludes backend execution costs of timestamp instrumentation itself.
    pub host_encode_ms: f64,
}
struct Resources {
    query: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    staging: wgpu::Buffer,
}
pub struct TimestampProfiler {
    owner: u64,
    status: TimestampStatus,
    period: Option<f32>,
    max_passes: u32,
    resources: Option<Resources>,
    labels: Vec<String>,
    resolved: bool,
    encode_ms: f64,
    poisoned: bool,
    last_completed_end: Option<u64>,
}
impl TimestampProfiler {
    /// At most 256 named passes (512 queries). Disabled/unsupported contexts
    /// allocate no profiling GPU resources and produce explicit empty reports.
    pub fn new(ctx: &GpuContext, max_passes: u32) -> Result<Self, GpuError> {
        if !(1..=256).contains(&max_passes) {
            return Err(GpuError::Capacity(
                "timestamp pass capacity must be 1..256".into(),
            ));
        }
        let status = ctx.timestamp_status();
        let resources = if status == TimestampStatus::Available {
            let bytes = u64::from(max_passes) * 16;
            Some(Resources {
                query: ctx.device.create_query_set(&wgpu::QuerySetDescriptor {
                    label: Some("named device pass timestamps"),
                    ty: wgpu::QueryType::Timestamp,
                    count: max_passes * 2,
                }),
                resolve: ctx.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("reusable timestamp resolve"),
                    size: bytes,
                    usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
                    mapped_at_creation: false,
                }),
                staging: ctx.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("reusable timestamp readback"),
                    size: bytes,
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                }),
            })
        } else {
            None
        };
        let period = resources.as_ref().map(|_| ctx.queue.get_timestamp_period());
        if period.is_some_and(|p| !p.is_finite() || p <= 0.) {
            return Err(GpuError::Device("invalid device timestamp period".into()));
        }
        Ok(Self {
            owner: ctx.id,
            status,
            period,
            max_passes,
            resources,
            labels: Vec::with_capacity(max_passes as usize),
            resolved: false,
            encode_ms: 0.,
            poisoned: false,
            last_completed_end: None,
        })
    }
    pub fn buffer_bytes(&self) -> u64 {
        self.resources
            .as_ref()
            .map_or(0, |r| r.resolve.size() + r.staging.size())
    }
    fn check_health(&self) -> Result<(), GpuError> {
        if self.poisoned {
            Err(GpuError::Device(
                "timestamp readback failed; discard and recreate profiler".into(),
            ))
        } else {
            Ok(())
        }
    }
    /// Supply this result to ComputePassDescriptor::timestamp_writes. Each named
    /// pass receives its own beginning/end pair, requiring only TIMESTAMP_QUERY.
    pub fn pass(
        &mut self,
        label: &str,
    ) -> Result<Option<wgpu::ComputePassTimestampWrites<'_>>, GpuError> {
        self.check_health()?;
        if self.resolved {
            return Err(GpuError::Invalid("collect timestamps before reuse".into()));
        }
        let Some(resources) = &self.resources else {
            return Ok(None);
        };
        if self.labels.len() >= self.max_passes as usize {
            return Err(GpuError::Capacity(
                "timestamp pass capacity exhausted".into(),
            ));
        }
        let start = Instant::now();
        let index = self.labels.len() as u32 * 2;
        self.labels.push(label.into());
        self.encode_ms += start.elapsed().as_secs_f64() * 1000.;
        Ok(Some(wgpu::ComputePassTimestampWrites {
            query_set: &resources.query,
            beginning_of_pass_write_index: Some(index),
            end_of_pass_write_index: Some(index + 1),
        }))
    }
    /// Encode once after the final profiled pass, before submitting that encoder.
    pub fn resolve(&mut self, encoder: &mut wgpu::CommandEncoder) -> Result<(), GpuError> {
        self.check_health()?;
        if self.resolved {
            return Err(GpuError::Invalid(
                "timestamp queries already resolved".into(),
            ));
        }
        let start = Instant::now();
        let count = self.labels.len() as u32 * 2;
        if let Some(r) = &self.resources
            && count > 0
        {
            encoder.resolve_query_set(&r.query, 0..count, &r.resolve, 0);
            encoder.copy_buffer_to_buffer(&r.resolve, 0, &r.staging, 0, u64::from(count) * 8);
        }
        self.resolved = true;
        self.encode_ms += start.elapsed().as_secs_f64() * 1000.;
        Ok(())
    }
    /// Submit resolve commands before calling. Mapping waits for their completion.
    /// Collection resets the cycle only after staging is unmapped. Zero/missing
    /// and backward samples produce explicit invalid phases with no duration;
    /// no hardware wrap width or zero-work interpretation is assumed. Each new
    /// cycle also rejects samples older than the previous collection's valid
    /// high-water mark, detecting stale nonzero samples when a write is missing.
    pub fn collect(&mut self, ctx: &GpuContext) -> Result<DeviceProfile, GpuError> {
        self.check_health()?;
        if self.owner != ctx.id {
            return Err(GpuError::Invalid(
                "timestamp profiler belongs to another context".into(),
            ));
        }
        if !self.resolved {
            return Err(GpuError::Invalid(
                "resolve timestamp queries before collection".into(),
            ));
        }
        // Any map/poll error leaves this profiler explicitly poisoned. Pending
        // work is never reused; recreate it. Completed reads can reset safely.
        self.poisoned = true;
        let start = Instant::now();
        let count = self.labels.len() as u32 * 2;
        let mut phases = Vec::with_capacity(self.labels.len());
        if let Some(r) = &self.resources
            && count > 0
        {
            let bytes = u64::from(count) * 8;
            let (tx, rx) = mpsc::channel();
            r.staging
                .slice(0..bytes)
                .map_async(wgpu::MapMode::Read, move |result| {
                    let _ = tx.send(result);
                });
            ctx.device
                .poll(wgpu::PollType::wait_indefinitely())
                .map_err(|e| GpuError::Device(e.to_string()))?;
            rx.recv()
                .map_err(|e| GpuError::Device(e.to_string()))?
                .map_err(|e| GpuError::Device(e.to_string()))?;
            let values = {
                let view = r.staging.slice(0..bytes).get_mapped_range().map_err(|e| {
                    r.staging.unmap();
                    GpuError::Device(e.to_string())
                })?;
                view.as_chunks::<8>()
                    .0
                    .iter()
                    .map(|b| u64::from_le_bytes(*b))
                    .collect::<Vec<_>>()
            };
            r.staging.unmap();
            for (label, pair) in self.labels.iter().zip(values.as_chunks::<2>().0) {
                phases.push(decode_phase(
                    label.clone(),
                    pair[0],
                    pair[1],
                    self.period.unwrap(),
                    self.last_completed_end,
                ));
            }
        }
        // Collection has completed and unmapped this cycle. A subsequent cycle
        // on this same queue must occur after every valid endpoint seen here.
        if let Some(end) = phases.iter().filter(|p| p.valid).map(|p| p.end_ticks).max() {
            self.last_completed_end = Some(self.last_completed_end.map_or(end, |old| old.max(end)));
        }
        let report = DeviceProfile {
            status: self.status,
            phases,
            timestamp_period_ns: self.period,
            buffer_bytes: self
                .resources
                .as_ref()
                .map_or(0, |r| r.resolve.size() + r.staging.size()),
            query_capacity: if self.resources.is_some() {
                self.max_passes * 2
            } else {
                0
            },
            query_count: count,
            host_collect_ms: start.elapsed().as_secs_f64() * 1000.,
            host_encode_ms: self.encode_ms,
        };
        self.labels.clear();
        self.resolved = false;
        self.encode_ms = 0.;
        self.poisoned = false;
        Ok(report)
    }
}

fn decode_phase(
    name: String,
    start_ticks: u64,
    end_ticks: u64,
    period_ns: f32,
    previous_end: Option<u64>,
) -> DevicePhase {
    let stale =
        previous_end.is_some_and(|previous| start_ticks < previous || end_ticks <= previous);
    let duration = end_ticks
        .checked_sub(start_ticks)
        .filter(|_| start_ticks != 0 && end_ticks != 0 && !stale);
    DevicePhase {
        name,
        milliseconds: duration.map(|ticks| ticks as f64 * f64::from(period_ns) / 1_000_000.),
        valid: duration.is_some(),
        invalid_reason: if duration.is_some() {
            None
        } else {
            Some(
                if start_ticks == 0 || end_ticks == 0 {
                    "missing/zero device timestamp sample"
                } else if stale {
                    "stale device timestamp sample from a previous collection"
                } else {
                    "backward/wrapped device timestamps"
                }
                .into(),
            )
        },
        start_ticks,
        end_ticks,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_samples_are_not_zero_duration_and_conversion_is_explicit() {
        for (start, end) in [(0, 0), (0, 25), (25, 0), (25, 24)] {
            let phase = decode_phase("invalid".into(), start, end, 2., None);
            assert_eq!(phase.milliseconds, None);
            assert!(!phase.valid);
            assert!(phase.invalid_reason.is_some());
            assert_eq!(phase.start_ticks, start);
            assert_eq!(phase.end_ticks, end);
        }
        let phase = decode_phase("valid".into(), 1000, 2000, 2., None);
        assert_eq!(phase.milliseconds, Some(0.002));
        assert!(phase.valid);
        assert_eq!(phase.invalid_reason, None);
        let quantized = decode_phase("equal nonzero".into(), 1000, 1000, 2., None);
        assert_eq!(quantized.milliseconds, Some(0.));
    }
    #[test]
    fn repeated_nonzero_samples_from_completed_cycles_are_stale() {
        let first = decode_phase("cycle1".into(), 1000, 2000, 1., None);
        assert!(first.valid);
        for (start, end) in [(1000, 2000), (1999, 3000), (2000, 2000)] {
            let stale = decode_phase("cycle2".into(), start, end, 1., Some(first.end_ticks));
            assert!(!stale.valid);
            assert_eq!(stale.milliseconds, None);
            assert!(stale.invalid_reason.unwrap().contains("stale"));
        }
        let next = decode_phase("cycle2fresh".into(), 2000, 3000, 1., Some(first.end_ticks));
        assert!(next.valid);
        assert_eq!(next.milliseconds, Some(0.001));
        let missing = decode_phase("cycle2missing".into(), 0, 0, 1., Some(first.end_ticks));
        assert_eq!(missing.milliseconds, None);
        assert!(missing.invalid_reason.unwrap().contains("missing"));
    }
    #[test]
    fn disabled_context_has_explicit_no_data_and_no_buffers() {
        let ctx = GpuContext::new().unwrap();
        assert_eq!(ctx.timestamp_status(), TimestampStatus::Disabled);
        let mut profiler = TimestampProfiler::new(&ctx, 2).unwrap();
        assert!(profiler.collect(&ctx).is_err());
        assert!(profiler.pass("disabled").unwrap().is_none());
        let mut encoder = ctx.device.create_command_encoder(&Default::default());
        profiler.resolve(&mut encoder).unwrap();
        ctx.queue.submit([encoder.finish()]);
        let other = GpuContext::new().unwrap();
        assert!(profiler.collect(&other).is_err());
        let report = profiler.collect(&ctx).unwrap();
        assert_eq!(report.status, TimestampStatus::Disabled);
        assert!(report.phases.is_empty());
        assert_eq!(report.buffer_bytes, 0);
        assert_eq!(report.query_count, 0);
        assert_eq!(report.timestamp_period_ns, None);
    }
    /// Diagnostic reproduction for suspicious Metal zero-duration samples.
    /// Run explicitly with --ignored --nocapture; verifies every output value.
    #[test]
    #[ignore = "manual Metal timestamp copy-before-compute diagnostic"]
    fn copy_before_compute_timestamp_diagnostic() {
        let ctx = GpuContext::new_with_profiling(true).unwrap();
        if ctx.timestamp_status() != TimestampStatus::Available {
            eprintln!(
                "timestamp status {:?}; no device timing",
                ctx.timestamp_status()
            );
            return;
        }
        let shader=ctx.device.create_shader_module(wgpu::ShaderModuleDescriptor {label:Some("copy timestamp reproduction"),source:wgpu::ShaderSource::Wgsl("@group(0) @binding(0) var<storage,read> config:array<u32>; @group(0) @binding(1) var<storage,read_write> output:array<u32>; @compute @workgroup_size(64) fn main(@builtin(global_invocation_id) id:vec3<u32>){ if id.x>=arrayLength(&output){return;} var value=id.x^config[0];for(var k=0u;k<256u;k++){value=value*1664525u+1013904223u;}output[id.x]=value;}".into())});
        let pipeline = ctx
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: None,
                layout: None,
                module: &shader,
                entry_point: Some("main"),
                compilation_options: Default::default(),
                cache: None,
            });
        let mut profile = TimestampProfiler::new(&ctx, 32).unwrap();
        for (prepasses, separate_prepasses, copy_before, separate_copy) in [
            (0, false, false, false),
            (0, false, true, false),
            (0, false, false, true),
            (1, false, false, false),
            (1, true, false, false),
            (17, false, false, false),
            (17, true, false, false),
        ] {
            let source = ctx.init(bytemuck::cast_slice(&[7u32]), "source config");
            let config = ctx.init(bytemuck::cast_slice(&[7u32]), "compute config");
            let output = ctx.allocate(65536 * 4, "diagnostic output");
            let bind = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: config.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: output.as_entire_binding(),
                    },
                ],
            });
            let mut encoder = ctx.device.create_command_encoder(&Default::default());
            if separate_copy {
                encoder.copy_buffer_to_buffer(&source, 0, &config, 0, 4);
                ctx.queue.submit([encoder.finish()]);
                encoder = ctx.device.create_command_encoder(&Default::default());
            }
            if prepasses > 0 {
                for _ in 0..prepasses {
                    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("prepass"),
                        timestamp_writes: profile.pass("prepass").unwrap(),
                    });
                    pass.set_pipeline(&pipeline);
                    pass.set_bind_group(0, &bind, &[]);
                    pass.dispatch_workgroups(1, 1, 1);
                }
                if separate_prepasses {
                    ctx.queue.submit([encoder.finish()]);
                    encoder = ctx.device.create_command_encoder(&Default::default());
                }
            }
            if copy_before {
                encoder.copy_buffer_to_buffer(&source, 0, &config, 0, 4);
            }
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("measured"),
                    timestamp_writes: profile.pass("measured").unwrap(),
                });
                pass.set_pipeline(&pipeline);
                pass.set_bind_group(0, &bind, &[]);
                pass.dispatch_workgroups(1024, 1, 1);
            }
            profile.resolve(&mut encoder).unwrap();
            ctx.queue.submit([encoder.finish()]);
            let report = profile.collect(&ctx).unwrap();
            let phase = report.phases.last().unwrap();
            eprintln!(
                "prepasses={prepasses} separate_prepasses={separate_prepasses} copy_before={copy_before} separate_copy={separate_copy} period_ns={:?} measured={phase:?}",
                report.timestamp_period_ns
            );
            let bytes = ctx.read(&output, 65536 * 4).unwrap();
            for (i, b) in bytes.as_chunks::<4>().0.iter().enumerate() {
                let mut expected = i as u32 ^ 7;
                for _ in 0..256 {
                    expected = expected.wrapping_mul(1664525).wrapping_add(1013904223);
                }
                assert_eq!(u32::from_le_bytes(*b), expected);
            }
            // Zero is diagnostic evidence, not interpreted as zero work: output
            // checks above establish that every invocation actually completed.
        }
    }
    #[test]
    fn supported_named_passes_collect_and_reuse_bounded_resources() {
        let ctx = GpuContext::new_with_profiling(true).unwrap();
        let mut profiler = TimestampProfiler::new(&ctx, 2).unwrap();
        let output = ctx.init(bytemuck::cast_slice(&[0u32]), "timestamp smoke output");
        let shader=ctx.device.create_shader_module(wgpu::ShaderModuleDescriptor {label:Some("timestamp smoke shader"),source:wgpu::ShaderSource::Wgsl("@group(0) @binding(0) var<storage,read_write> value:array<u32>; @compute @workgroup_size(1) fn main(){value[0]=value[0]+1u;}".into())});
        let pipeline = ctx
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: None,
                layout: None,
                module: &shader,
                entry_point: Some("main"),
                compilation_options: Default::default(),
                cache: None,
            });
        let bind = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: output.as_entire_binding(),
            }],
        });
        let mut expected = 0u32;
        for cycle in 0..2 {
            let labels = if cycle == 0 {
                &["first"][..]
            } else {
                &["first", "second"][..]
            };
            let mut encoder = ctx.device.create_command_encoder(&Default::default());
            for &label in labels {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some(label),
                    timestamp_writes: profiler.pass(label).unwrap(),
                });
                pass.set_pipeline(&pipeline);
                pass.set_bind_group(0, &bind, &[]);
                pass.dispatch_workgroups(1, 1, 1);
                expected += 1;
            }
            if cycle == 1 && ctx.timestamp_status() == TimestampStatus::Available {
                assert!(profiler.pass("capacity").is_err());
            }
            profiler.resolve(&mut encoder).unwrap();
            assert!(profiler.resolve(&mut encoder).is_err());
            assert!(profiler.pass("uncollected").is_err());
            ctx.queue.submit([encoder.finish()]);
            let report = profiler.collect(&ctx).unwrap();
            assert_eq!(report.status, ctx.timestamp_status());
            if report.status == TimestampStatus::Available {
                assert_eq!(
                    report
                        .phases
                        .iter()
                        .map(|p| p.name.as_str())
                        .collect::<Vec<_>>(),
                    labels
                );
                assert!(report.phases.iter().all(|p| {
                    p.milliseconds.is_some_and(|ms| ms.is_finite() && ms >= 0.)
                        || (!p.valid && p.invalid_reason.is_some())
                }));
                assert_eq!(report.query_count, labels.len() as u32 * 2);
                assert_eq!(report.query_capacity, 4);
                assert_eq!(report.buffer_bytes, 64);
                assert!(report.timestamp_period_ns.unwrap() > 0.);
            } else {
                assert_eq!(report.status, TimestampStatus::Unsupported);
                assert!(report.phases.is_empty());
                assert_eq!(report.buffer_bytes, 0);
            }
            assert!(report.host_collect_ms >= 0., "cycle {cycle}");
            let bytes = ctx.read(&output, 4).unwrap();
            assert_eq!(u32::from_le_bytes(bytes.try_into().unwrap()), expected);
        }
        assert!(TimestampProfiler::new(&ctx, 0).is_err());
        assert!(TimestampProfiler::new(&ctx, 257).is_err());
    }
}
